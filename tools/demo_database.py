"""Admit only an explicit, local Console demonstration database.

The marker identifies a file format. It does not confer authority. Never seed,
repair or add tables to an arbitrary existing SQLite database.
"""
from __future__ import annotations

from contextlib import contextmanager
import os
from pathlib import Path
import sqlite3
import sys

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import factory_lab as lab
import factory_lab_store as journal
from demo_format import (
    APPLICATION_ID, CURRENT, VERSION, _INVALID, _entry, _format, _identity, _sidecars,
    filename, inspect_existing, validate_connection,
)

_ENROLLMENT = """CREATE TABLE lab_enrollment (
    node_id TEXT PRIMARY KEY NOT NULL, entry TEXT NOT NULL)"""


class DemoDatabase:
    def __init__(self, value):
        try:
            self.path = filename(value)
            self._admit()
            self.database = journal.Database(self.path, self.check)
        except (OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError,
                OverflowError, AttributeError, RecursionError) as exc:
            raise ValueError(_INVALID) from exc

    def check(self, db=None):
        if _identity(self.path) != self._file or db is not None and _format(db) != CURRENT:
            raise ValueError(_INVALID)
        _sidecars(self.path, active=True)

    def _admit(self):
        path = self.path
        if not os.access(path.parent, os.W_OK | os.X_OK):
            raise ValueError(_INVALID)
        _sidecars(path)
        if os.path.lexists(path):
            self._file, previous = inspect_existing(path, legacy=True, validate_state=lab._validate_state)
            if not os.access(path, os.R_OK | os.W_OK):
                raise ValueError(_INVALID)
            if previous == CURRENT:
                self.check()
                return
        else:
            with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb") as file:
                info = os.fstat(file.fileno())
                self._file = info.st_dev, info.st_ino
            previous = None
        # Recheck under a write lock. An old journal keeps every receipt,
        # pending proposal and checkpoint; only the format and registry change.
        self.check()
        with journal.Database(path).transaction(write=True) as db:
            self.check()
            if previous is not None:
                if validate_connection(db, legacy=True, validate_state=lab._validate_state) != previous:
                    raise ValueError(_INVALID)
            elif db.execute("SELECT count(*) FROM sqlite_master").fetchone()[0]:
                raise ValueError(_INVALID)
            journal.Journal._recover(db, lab._initial())
            db.execute(_ENROLLMENT)
            db.execute(f"PRAGMA application_id={APPLICATION_ID}")
            db.execute(f"PRAGMA user_version={VERSION}")
            self.check(db)

    def nodes(self):
        with self.database.transaction() as db:
            return {node: _entry(node, raw) for node, raw in db.execute(
                "SELECT node_id,entry FROM lab_enrollment")}

    @contextmanager
    def enrollment(self, node):
        with self.database.transaction(write=True) as db:
            row = db.execute("SELECT entry FROM lab_enrollment WHERE node_id=?", (node,)).fetchone()
            entry = _entry(node, row[0]) if row else {}
            yield entry
            raw = journal.canonical(entry)
            _entry(node, raw)
            db.execute("INSERT OR REPLACE INTO lab_enrollment VALUES(?,?)", (node, raw))


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] != "--demo-db":
        raise SystemExit("Usage: demo_database.py --demo-db PATH")
    try:
        DemoDatabase(sys.argv[2])
    except ValueError as error:
        raise SystemExit(str(error)) from None
