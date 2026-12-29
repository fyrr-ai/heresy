"""Run a command against ClickHouse without a ClickHouse server.

    python serve.py FOLDER COMMAND ARGS...

Answers the HTTP interface of ClickHouse on 127.0.0.1 with chDB, the ClickHouse
engine as a Python package. The command finds the port in CLICKHOUSE_PORT. The
databases stay in FOLDER, and the exit code is the one of the command. There are
no users, grants or clusters, and no compressed or streamed request bodies.

Needs chdb-core==26.11.1. In 26.12.0, DELETE with a subquery fails, and with it
the strategies delete+insert and microbatch.
"""

import json
import os
import re
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, urlsplit

# The engine reads this when it loads. Without it, results depend on the machine.
os.environ.setdefault("TZ", "UTC")
import chdb  # noqa: E402

# Parts of the URL that are not settings of the engine.
NOT_SETTINGS = {
    "buffer_size", "client_protocol_version", "close_session", "compress", "database", "decompress",
    "default_format", "password", "query", "query_id", "quota_key", "role", "session_check",
    "session_id", "session_timeout", "stacktrace", "user", "wait_end_of_query",
}  # fmt: skip


def quote(text, mark="'"):
    return mark + text.replace("\\", "\\\\").replace(mark, "\\" + mark) + mark


class Session:
    """One connection to the engine, with its own temporary tables and SET values."""

    def __init__(self, folder):
        self.lock = threading.Lock()
        self.before = {}  # the settings of the last URL, with the values to go back to
        self.engine = chdb.connect(folder)
        # chDB takes "1 + 1" as a query. A server does not.
        self.engine.query("SET implicit_select = 0")

    def run(self, sql, database, settings, parameters):
        """Return the result, and whether the statement is one that has a result."""
        with self.lock:
            self.engine.query(f"USE {quote(database, '`')}")
            self.change_settings(settings)
            facts = self.engine._conn.classify_query(sql.decode(errors="replace"))
            if facts["statement_count"] > 1:  # chDB would run them all
                raise RuntimeError("Code: 62. DB::Exception: Multi-statements are not allowed. (SYNTAX_ERROR)")
            result = self.engine.query(sql, "TabSeparated", params=parameters)
            return result.bytes(), facts["query_class"].name == "READ_ONLY"

    def change_settings(self, settings):
        """Settings in a URL hold for one request, but chDB only has SET, which stays."""
        if new := settings.keys() - self.before.keys():
            names = ", ".join(map(quote, new))
            rows = self.engine.query(
                f"SELECT name, value, changed FROM system.settings WHERE name IN ({names})", "JSONEachRow"
            )
            for row in map(json.loads, rows.bytes().splitlines()):
                # Automatic values come with quotes: 'auto(8)'.
                self.before[row["name"]] = quote(row["value"].strip("'")) if row["changed"] else "DEFAULT"
        changes = {name: self.before.pop(name) for name in self.before.keys() - settings.keys()}
        changes |= {name: quote(value) for name, value in settings.items()}
        if changes:
            self.engine.query("SET " + ", ".join(f"{quote(k, '`')} = {v}" for k, v in changes.items()))


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    disable_nagle_algorithm = True  # otherwise every answer waits 40 ms

    def do_POST(self):
        if "Content-Length" not in self.headers or "Content-Encoding" in self.headers:
            self.close_connection = True
            return self.answer(501, b"serve.py reads only plain bodies with a Content-Length")
        body = self.rfile.read(int(self.headers["Content-Length"]))
        url = dict(parse_qsl(urlsplit(self.path).query, keep_blank_values=True))
        sql = url["query"].encode() + b"\n" + body if "query" in url else body
        parameters = {k.removeprefix("param_"): v for k, v in url.items() if k.startswith("param_")}
        settings = {k: v for k, v in url.items() if k not in NOT_SETTINGS and not k.startswith("param_")}
        headers = {"X-ClickHouse-Query-Id": url.get("query_id", "")}
        session = self.server.session(url.get("session_id"))
        try:
            data, has_result = session.run(sql, url.get("database", "default"), settings, parameters)
        except RuntimeError as error:
            code = re.match(r"Code: (\d+)", str(error))
            headers["X-ClickHouse-Exception-Code"] = code[1] if code else "0"
            return self.answer(500, f"{error} (version {chdb.engine_version})\n".encode(), headers)
        finally:
            if "session_id" not in url:
                session.engine.close()
        if has_result:
            headers["X-ClickHouse-Format"] = "TabSeparated"
        self.answer(200, data, headers)

    def answer(self, status, data, headers={}):
        self.send_response(status)
        for name, value in {**headers, "Content-Length": len(data)}.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, folder):
        super().__init__(("127.0.0.1", 0), Handler)
        self.folder, self.sessions, self.lock = folder, {}, threading.Lock()

    def session(self, name):
        """Sessions stay open until the command ends."""
        if name is None:
            return Session(self.folder)
        with self.lock:
            if name not in self.sessions:
                self.sessions[name] = Session(self.folder)
            return self.sessions[name]


def main(folder, *command):
    os.makedirs(folder, exist_ok=True)
    engine = chdb.connect(folder)  # the engine runs as long as one connection is open
    with Server(folder) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        environment = {**os.environ, "CLICKHOUSE_PORT": str(server.server_port)}
        code = subprocess.call(command, env=environment)
        server.shutdown()
    for session in server.sessions.values():
        session.engine.close()
    engine.close()
    return code if code >= 0 else 128 - code


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    sys.exit(main(*sys.argv[1:]))
