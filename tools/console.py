#!/usr/bin/env -S python3 -IB
"""Single startup boundary for the local Console Web, on its standard loopback port."""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import local_web


class _Once(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest) is not None:
            parser.error(f"{option_string} 只能指定一次。")
        setattr(namespace, self.dest, True if self.nargs == 0 else values)


def _path(value: str) -> str:
    if not value.strip() or value == "-" or not value.isprintable():
        raise argparse.ArgumentTypeError("需要有效的本地路径。")
    return value


def _host(value: str) -> str:
    """回环名照旧；另接受显式 IPv4 字面量（LAN 演示绑定，bind 自限本机地址）。"""
    import re
    if value in ("localhost", "127.0.0.1") or re.fullmatch(
            r"(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}", value):
        return value
    raise argparse.ArgumentTypeError("host 仅接受 localhost/127.0.0.1 或显式 IPv4 字面量。")


def arguments(argv=None):
    parser = argparse.ArgumentParser(allow_abbrev=False, description="Tachy Console Web 默认打开集群管理。")
    parser.add_argument("--host", action=_Once, type=_host)
    parser.add_argument("--port", action=_Once, choices=[str(local_web.WEB_PORT)])
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--cluster", action=_Once, type=_path, metavar="PATH", help="管理模式的集群清单")
    modes.add_argument("--demo-db", action=_Once, type=_path, metavar="PATH", help="显式打开独立的演示库")
    modes.add_argument("--stop", action=_Once, nargs=0, help="只关闭当前用户的标准 Console Web")
    parser.add_argument("--observations", action=_Once, type=_path, metavar="DIR", help="与集群清单配合的观测目录")
    args = parser.parse_args(argv)
    if args.observations and not args.cluster:
        parser.error("--observations 必须和 --cluster 一起指定。")
    if args.cluster and not Path(args.cluster).is_file():
        parser.error("--cluster 需要已存在的集群清单。")
    if args.observations and not Path(args.observations).is_dir():
        parser.error("--observations 需要已存在的目录。")
    return args


def make_handler(args):
    # Loading either side can inspect its own files. Decide the mode first,
    # then validate its inputs before asking an existing user session to drain.
    if args.demo_db:
        import demo_server
        return demo_server.make_handler(args.demo_db)
    import management
    return management.make_handler(Path(args.cluster) if args.cluster else None,
                                   Path(args.observations) if args.observations else None)


def main(argv=None):
    args = arguments(argv)
    if args.stop:
        local_web.stop()
        return
    try:
        handler = make_handler(args)
    except (OSError, ValueError) as exc:
        raise SystemExit(f"Console 启动前检查失败。{exc}") from None
    local_web.serve((args.host or "127.0.0.1", local_web.WEB_PORT), handler)


if __name__ == "__main__":
    main()
