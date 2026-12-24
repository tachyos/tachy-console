"""Startup and file admission tests. Never bind the operator's standard port."""
from contextlib import closing, redirect_stderr
import io
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import console
from demo_database import DemoDatabase
from demo_format import APPLICATION_ID, VERSION, validate_existing
from factory_lab import FactoryLab
from test_factory_lab import fixture


class ConsoleMode(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.db = self.root / "演示 A"

    def test_both_commands_default_to_management_without_loading_demo_modules(self):
        # Separate interpreters also exercise -I, historical entry points and
        # stale environment overrides. Replace only the bind and mode handler.
        check = """
import runpy, sys, types
sys.path.insert(0, '.')
import local_web
calls = []
def handler(cluster, observations):
    assert cluster is None and observations is None
    return 'managed'
sys.modules['management'] = types.SimpleNamespace(make_handler=handler)
local_web.serve = lambda address, mode: calls.append((address, mode))
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name='__main__')
assert calls == [(('127.0.0.1', 7316), 'managed')]
assert not {'demo_server', 'factory_gateway', 'factory_lab', 'token_reports',
            'demo_format', 'demo_database', 'probe_report'}.intersection(sys.modules)
"""
        for name in ("console.py", "demo_server.py"):
            with self.subTest(name=name):
                result = subprocess.run(
                    [sys.executable, "-IBc", check, name], cwd=TOOLS, timeout=8,
                    capture_output=True, text=True,
                    env={**os.environ, "TACHY_FACTORY_LAB_DB": str(self.db),
                         "TACHY_NODE_REGISTRY": str(self.db), "TACHY_FACTORY_LAB_BIN": "bad"},
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertFalse(self.db.exists())

    def test_management_inputs_and_stop(self):
        path = self.root / "cluster.json"
        path.write_text("{}")
        manager = Mock()
        with patch.dict(sys.modules, management=SimpleNamespace(make_handler=manager)), \
                patch.object(console.local_web, "serve") as serve, patch.object(console.local_web, "stop") as stop:
            console.main(["--host", "localhost", "--port", "7316", "--cluster", str(path),
                          "--observations", str(self.root)])
            manager.assert_called_once_with(path, self.root)
            serve.assert_called_once_with(("localhost", 7316), manager.return_value)
            console.main(["--stop"])
            stop.assert_called_once_with()
            self.assertEqual(serve.call_count, 1)

    def test_arguments_fail_closed_before_handover(self):
        path = str(self.db)
        bad = [
            ["--demo"], ["--demo-d", path], ["--demo-db"], ["--demo-db="],
            ["--demo-db", "  "], ["--demo-db", "-"], ["--demo-db", ":memory:"],
            ["--demo-db", path, "--demo-db", path], ["--demo-db", path, "--stop"],
            ["--demo-db", path, "--cluster", path], ["--demo-db", path, "--observations", "."],
            ["--observations", "."], ["--cluster", path], ["--cluster", "."],
            ["--cluster", __file__, "--cluster", __file__],
            ["--cluster", __file__, "--observations", __file__],
            ["--cluster", __file__, "--observations", ".", "--observations", "."],
            ["--host", "0.0.0.0"], ["--port", "7317"], ["--stop", "--stop"],
            ["--port", "7316", "--port", "7316"], ["--host", "localhost", "--host", "localhost"],
        ]
        with patch.object(console.local_web, "serve") as serve, patch.object(console.local_web, "stop") as stop:
            for args in bad:
                with self.subTest(args=args), self.assertRaises(SystemExit), redirect_stderr(io.StringIO()):
                    console.main(args)
            serve.assert_not_called()
            stop.assert_not_called()
        self.assertFalse(self.db.exists())

    def old(self, path):
        lab = FactoryLab(path, fixture)

        def post(route, **values):
            return lab.handle("POST", "/api/lab/" + route, {"scope": "platform", **values})

        code, result = post("preview", revision=1, action="fail", target="N1")
        self.assertEqual(code, 200)
        code, result = post("apply", preview_id=result["preview"]["id"], idempotency_key="keep")
        self.assertEqual(code, 200)
        code, pending = post("preview", revision=2, action="recover", target="N1")
        self.assertEqual(code, 200)
        return result["receipt"], pending["preview"]

    def sql(self, path, *statements):
        with closing(sqlite3.connect(path)) as db, db:
            for statement in statements:
                result = db.execute(statement).fetchall()
        return result

    def rejected(self, path):
        before = (path.read_bytes(), path.stat().st_mtime_ns)
        with self.assertRaises((ValueError, OSError, sqlite3.Error)):
            validate_existing(path)
        with self.assertRaises(ValueError):
            DemoDatabase(path)
        self.assertEqual((path.read_bytes(), path.stat().st_mtime_ns), before)

    def test_new_database_and_embedded_validator_are_explicit_and_read_only(self):
        code = (TOOLS / "demo_format.py").read_text() + "\nvalidate_existing(sys.argv[1])"

        def run():
            return subprocess.run([sys.executable, "-IBc", code, str(self.db)], cwd=self.root,
                                  capture_output=True, timeout=8)

        self.assertNotEqual(run().returncode, 0)
        self.assertFalse(self.db.exists())
        DemoDatabase(self.db)
        self.assertEqual(stat.S_IMODE(self.db.stat().st_mode), 0o600)
        self.assertEqual(self.sql(self.db, "PRAGMA application_id"), [(APPLICATION_ID,)])
        self.assertEqual(self.sql(self.db, "PRAGMA user_version"), [(VERSION,)])
        before = (self.db.read_bytes(), self.db.stat().st_mtime_ns)
        self.assertEqual(run().returncode, 0)
        DemoDatabase(self.db)
        self.assertEqual((self.db.read_bytes(), self.db.stat().st_mtime_ns), before)
        self.assertEqual(list(self.root.iterdir()), [self.db])
        with self.db.open("ab") as file:
            file.write(b"trailing junk")
        self.rejected(self.db)

    def test_two_legacy_formats_preserve_history_receipts_and_previews(self):
        for older in (False, True):
            with self.subTest(older=older):
                path = self.root / str(older)
                original, pending = self.old(path)
                if older:
                    self.sql(path, "DROP TABLE lab_package")
                history = self.sql(path, "SELECT * FROM lab_history ORDER BY revision")
                proposals = self.sql(path, "SELECT * FROM lab_previews ORDER BY id")
                with self.assertRaises(ValueError):
                    validate_existing(path)
                store = DemoDatabase(path)
                validate_existing(path)
                self.assertEqual(self.sql(path, "SELECT * FROM lab_history ORDER BY revision"), history)
                self.assertEqual(self.sql(path, "SELECT * FROM lab_previews ORDER BY id"), proposals)
                lab = FactoryLab(store.database, fixture, existing_only=True)
                _, result = lab.handle("GET", "/api/lab/receipt?scope=platform&idempotency_key=keep", {})
                self.assertEqual(result["receipt"], original)
                _, result = lab.handle("GET", "/api/lab/proposals?scope=platform", {})
                self.assertEqual(result["proposals"], [pending])

    def test_wrong_paths_links_and_sidecars_are_untouched(self):
        self.db.write_bytes(b"foreign")
        link = self.root / "link"
        link.symlink_to(self.db)
        parent = self.root / "parent"
        parent.symlink_to(self.root, target_is_directory=True)
        bad = [self.root, self.root / "missing" / "db", parent / "new", link, str(self.db) + "/",
               "file:" + str(self.db), str(self.root / ":memory:"), self.root / ".." / "invalid"]
        for name in bad:
            with self.subTest(name=name), self.assertRaises(ValueError):
                DemoDatabase(name)
        self.assertEqual(self.db.read_bytes(), b"foreign")
        self.assertFalse((self.root / "missing").exists())
        self.assertFalse((self.root / "new").exists())
        path = self.root / "other"
        DemoDatabase(path)
        alias = self.root / "hardlink"
        os.link(path, alias)
        self.rejected(path)
        self.rejected(alias)
        alias.unlink()
        for suffix in ("-journal", "-shm", "-wal"):
            side = self.root / ("other" + suffix)
            side.symlink_to(self.db)
            self.rejected(path)
            side.unlink()
        self.assertEqual(self.db.read_bytes(), b"foreign")

    def test_foreign_blank_and_lookalike_databases_are_never_adopted(self):
        self.db.touch()
        self.rejected(self.db)
        self.db.write_bytes(b"not an exercise")
        self.rejected(self.db)
        self.db.unlink()
        self.sql(self.db, "CREATE TABLE production(id TEXT)")
        self.rejected(self.db)
        self.sql(self.db, f"PRAGMA application_id={APPLICATION_ID}", "PRAGMA user_version=1")
        self.rejected(self.db)
        self.db.unlink()
        self.old(self.db)
        self.sql(self.db, "CREATE VIEW foreign_view AS SELECT * FROM lab_history")
        self.rejected(self.db)
        self.sql(self.db, "DROP VIEW foreign_view", "UPDATE lab_history SET digest='broken' WHERE revision=1")
        self.rejected(self.db)

    def test_damage_prevents_startup_and_replacing_a_live_database_disables_writes(self):
        self.old(self.db)
        current = DemoDatabase(self.db)
        for idx, statement in enumerate((
            "PRAGMA user_version=2", "PRAGMA application_id=0",
            "CREATE TABLE unrelated(id)", "DROP TABLE lab_history",
            "CREATE TRIGGER extra AFTER INSERT ON lab_head BEGIN SELECT 1; END",
            "UPDATE lab_history SET state='{}' WHERE revision=1",
            "UPDATE lab_history SET event='{}' WHERE revision=2",
            "UPDATE lab_previews SET preview='{}'",
            "INSERT INTO lab_enrollment VALUES('spark','{}')",
        )):
            with self.subTest(statement=statement):
                damaged = self.root / str(idx)
                shutil.copyfile(self.db, damaged)
                self.sql(damaged, statement)
                self.rejected(damaged)
        self.db.rename(self.root / "old")
        DemoDatabase(self.db)
        before = self.db.read_bytes()
        with self.assertRaises(ValueError):
            with current.enrollment("spark"):
                self.fail("replacement file was opened for writing")
        self.assertEqual(self.db.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
