"""Private continuity marker for the local receiver. Grants no permission.

The UI can skip many refreshes. Bind each accepted heartbeat to the first
document of its uninterrupted sequence. A partial publish can only break this
association. The private observation directory is owned by the local operator.
No marker is accepted in a remote document or returned in the public snapshot.
"""

import hashlib
import json
import re

from management_plan import Problem, decode, exact, integer, read_bytes, require


def filename(name):
    return ".received-" + name


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def origin(fd, name, raw):
    try:
        token = decode(read_bytes(filename(name), 512, directory=fd))
        exact(token, "anchor document")
        anchor = token["anchor"]
        if (
            token["document"] == digest(raw)
            and isinstance(anchor, str)
            and re.fullmatch("[a-f0-9]{64}", anchor)
        ):
            return anchor
    except (OSError, Problem):
        pass
    return None


def receipt(fd, name, data, doc, now, limit):
    # Called under the import lock, after the ingress transition was checked.
    current = digest(data)
    anchor = None
    try:
        raw = read_bytes(name, limit, directory=fd)
    except FileNotFoundError:
        pass
    else:
        previous = decode(raw)
        pulse = previous.get("heartbeat")
        if (
            previous["generation"] == doc["generation"]
            and isinstance(pulse, dict)
            and (pulse.get("environment") == doc["heartbeat"]["environment"])
        ):
            require(integer(pulse.get("expires_ms"), now + 1), "旧登记已失效，请先核销并重新登记")
            anchor = origin(fd, name, raw)
    return json.dumps(
        {"anchor": anchor or current, "document": current}, separators=(",", ":")
    ).encode()
