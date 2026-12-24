"""Local SQLite journal for factory exercises. Checksums detect damaged files.

A database owner can rewrite these checksums. They confer no production
identity, approval, authority, or protection against a malicious operator.
"""
from __future__ import annotations

import sqlite3
from contextlib import closing, contextmanager
from pathlib import Path

if __package__:
    from .demo_format import _EVENT, _chain, _checkpoint, _digest, _verify, canonical
else:
    from demo_format import _EVENT, _chain, _checkpoint, _digest, _verify, canonical


def audit(db, initial, *, revision, run, before, limit):
    """Read one checkpoint and a bounded page without trusting a filtered subsequence."""
    page, state, anchor, initial_digest = [], None, None, None
    for latest, row, event in _chain(db, initial):
        at = revision if revision is not None else latest
        if row["revision"] == at:
            state, anchor = _checkpoint(row), event
        if revision == 1 and row["revision"] == 2:
            initial_digest = _checkpoint(row).get("initial_view_digest")
        if (event is not None and len(page) < limit and row["revision"] <= at
                and (before is None or row["revision"] < before)
                and (run is None or run in event["affected_run_ids"])):
            page.append(event)
    return latest, state, anchor, page, initial_digest


def append(db, state, event=None, intent=None):
    head = db.execute("SELECT revision,digest FROM lab_head WHERE id=1").fetchone()
    revision, raw = state["revision"], canonical(state)
    if revision != (head["revision"] + 1 if head else 1):
        raise ValueError("unexpected revision")
    # The approved action and target come from the stored preview, independently
    # of the generated receipt. Commit the checkpoint and both together.
    fields = [
        revision, canonical(event) if event else None, event["idempotency_key"] if event else None,
        intent["id"] if intent else None, intent["action"] if intent else None,
        intent["target"] if intent else None, _digest(raw), head["digest"] if head else "",
    ]
    digest = _digest(canonical(fields))
    db.execute(f"INSERT INTO lab_history({_EVENT},state) VALUES(?,?,?,?,?,?,?,?,?,?)",
               (*fields, digest, raw))
    _verify(db.execute("SELECT * FROM lab_history WHERE revision=?", (revision,)).fetchone(), full=True)
    db.execute("INSERT OR REPLACE INTO lab_head VALUES(1,?,?)", (revision, digest))


def load_state(db, previous=False):
    row = db.execute("SELECT h.* FROM lab_head a JOIN lab_history h ON "
                     "a.revision=h.revision AND a.digest=h.digest WHERE a.id=1").fetchone()
    if row is None:
        raise ValueError("inconsistent head")
    _verify(row, full=True)
    if previous:
        row = db.execute("SELECT * FROM lab_history WHERE revision=? AND digest=?",
                         (row["revision"] - 1, row["previous"])).fetchone()
        if row is None:
            raise ValueError("missing previous revision")
        _verify(row, full=True)
    return _checkpoint(row)


def events(db, revision, limit):
    rows = db.execute(f"SELECT {_EVENT} FROM lab_history WHERE revision>1 "
                      "ORDER BY revision DESC LIMIT ?", (limit,))
    result = [_verify(row) for row in rows]
    if (len(result) != min(limit, revision - 1)
            or any(e["revision"] != revision - i for i, e in enumerate(result))):
        raise ValueError("incomplete event sequence")
    return result


def receipt(db, key):
    row = db.execute("SELECT * FROM lab_history WHERE idempotency_key=?", (key,)).fetchone()
    return _verify(row, full=True) if row else None


def by_preview(db, pid):
    row = db.execute("SELECT * FROM lab_history WHERE preview_id=?", (pid,)).fetchone()
    return _verify(row, full=True) if row else None


class Database:
    """Use the same checked connection boundary for the journal and demo enrollment."""

    def __init__(self, path: Path, check=None):
        self.path = Path(path).absolute()
        self._check = check

    @contextmanager
    def transaction(self, write=False):
        if self._check:
            self._check()
        uri = self.path.as_uri() + "?mode=rw"
        with closing(sqlite3.connect(uri, uri=True, timeout=2.0)) as db, db:
            db.row_factory = sqlite3.Row
            db.execute("PRAGMA trusted_schema=OFF")
            db.execute("BEGIN IMMEDIATE" if write else "BEGIN")
            if self._check:
                self._check(db)
            yield db
            if write and self._check:
                self._check()


class Journal:
    def __init__(self, path: Path | Database, initial: dict, *, existing_only=False):
        if isinstance(path, Database):
            # An admitted demo database is never created or repaired on request.
            self._database, existing_only = path, True
        else:
            self._database = Database(path)
        path = self._database.path
        if not existing_only:
            path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            try:
                path.touch(mode=0o600, exist_ok=False)
            except FileExistsError:
                pass
        if path.is_symlink() or not path.is_file():
            raise ValueError("expected a regular lab database")
        try:
            with self.transaction(write=not existing_only) as db:
                if not existing_only:
                    self._recover(db, initial)
                else:
                    # Offline inspection must not create even an empty journal.
                    db.execute("SELECT id,revision,action,target,issued_ms,issued_tick,binding,"
                               "preview,dismissed_ms FROM lab_previews LIMIT 0")
                for _ in _chain(db, initial):
                    pass
        except (sqlite3.Error, ValueError, TypeError, KeyError, IndexError) as exc:
            raise ValueError("cannot recover local factory journal") from exc

    def transaction(self, write=False):
        return self._database.transaction(write)

    @staticmethod
    def _recover(db, initial):
        # One bounded, scope-keyed cache row per admitted immutable subject.
        # Never copy raw source bytes into lab_history or lab_previews.
        db.execute("""CREATE TABLE IF NOT EXISTS lab_package (
            slot TEXT PRIMARY KEY, attempt INTEGER NOT NULL, updated INTEGER NOT NULL,
            data BLOB NOT NULL CHECK (typeof(data)='blob' AND length(data) <= 1024))""")
        db.execute("""CREATE TABLE IF NOT EXISTS lab_head (
            id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, digest TEXT NOT NULL)""")
        db.execute("""CREATE TABLE IF NOT EXISTS lab_history (
            revision INTEGER PRIMARY KEY, state TEXT NOT NULL, event TEXT,
            idempotency_key TEXT UNIQUE, preview_id TEXT UNIQUE, action TEXT, target TEXT,
            state_digest TEXT NOT NULL, previous TEXT NOT NULL, digest TEXT NOT NULL)""")
        db.execute("""CREATE TABLE IF NOT EXISTS lab_previews (
            id TEXT PRIMARY KEY, revision INTEGER, action TEXT, target TEXT,
            issued_ms INTEGER, issued_tick INTEGER, binding TEXT,
            preview TEXT NOT NULL, dismissed_ms INTEGER)""")
        if (db.execute("SELECT 1 FROM lab_head").fetchone() is None
                and db.execute("SELECT 1 FROM lab_history").fetchone() is None):
            append(db, initial)
