"""An editor for scripts: talks to `xfmt --lsp` and keeps the text the way an editor does."""

import itertools
import json
import pathlib
import re
import subprocess
import tempfile
import urllib.parse

from guarded import GUARD

LINE = re.compile(r"[^\r\n]*(?:\r\n|\r|\n|$)")


class Text:
    """A text with positions as the protocol counts them, in UTF-8 or UTF-16 units."""

    def __init__(self, text: str, encoding: str) -> None:
        self.encoding = encoding
        self.replace(0, len(text), text, old="")

    def replace(self, start: int, end: int, new: str, old: str | None = None) -> None:
        text = self.text if old is None else old
        self.text = text[:start] + new + text[end:]
        self.starts = [0]
        for line in LINE.finditer(self.text):
            if line[0].endswith(("\r", "\n")):
                self.starts.append(line.end())

    def width(self, text: str) -> int:
        return (
            len(text.encode("utf-16-le")) // 2 if self.encoding == "utf-16" else len(text.encode())
        )

    def position(self, offset: int) -> dict:
        low, high = 0, len(self.starts)
        while high - low > 1:
            middle = (low + high) // 2
            low, high = (middle, high) if self.starts[middle] <= offset else (low, middle)
        column = self.width(self.text[self.starts[low] : offset])
        return {"line": low, "character": column}

    def offset(self, position: dict) -> int:
        at, wanted = self.starts[position["line"]], position["character"]
        while wanted > 0:
            wanted -= self.width(self.text[at])
            at += 1
        if wanted < 0:
            raise ValueError(f"{position} is inside a character")
        return at

    def span(self, found: dict) -> tuple[int, int]:
        return self.offset(found["start"]), self.offset(found["end"])

    def apply(self, edits: list[dict]) -> list[dict]:
        """Applies the edits of one answer. Returns them as changes, to be sent in that order."""
        spans = [(*self.span(edit["range"]), edit) for edit in edits]
        for (_, end, _), (start, _, _) in itertools.pairwise(spans):
            if end > start:
                raise ValueError("edits overlap or are out of order")
        pieces, at = [], 0
        for start, end, edit in spans:
            pieces += [self.text[at:start], edit["newText"]]
            at = end
        self.replace(0, len(self.text), "".join([*pieces, self.text[at:]]))
        return [{"range": edit["range"], "text": edit["newText"]} for edit in reversed(edits)]


class Editor:
    def __init__(self, binary: pathlib.Path, folder: pathlib.Path, encoding: str) -> None:
        command = [GUARD, "--gb", "1.5", "--seconds", "60", "--", binary, "--lsp"]
        self.log = tempfile.TemporaryFile()
        self.server = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log
        )
        self.folder = folder
        self.next_id = 0
        self.published: dict[tuple[str, int | None], list[dict]] = {}
        self.request(
            "initialize",
            {
                "capabilities": {"general": {"positionEncodings": [encoding]}},
                "workspaceFolders": [{"uri": self.uri("."), "name": folder.name}],
            },
        )
        self.notify("initialized", {})

    def uri(self, name: str) -> str:
        return "file://" + urllib.parse.quote(str((self.folder / name).resolve()))

    def send(self, message: dict) -> None:
        body = json.dumps({"jsonrpc": "2.0", **message}).encode()
        self.server.stdin.write(b"Content-Length: %d\r\n\r\n%s" % (len(body), body))
        self.server.stdin.flush()

    def receive(self) -> dict:
        size = 0
        while (header := self.server.stdout.readline()) != b"\r\n":
            if not header:
                raise EOFError(f"the server ended with {self.server.wait()}")
            name, _, value = header.partition(b":")
            if name.lower() == b"content-length":
                size = int(value)
        message = json.loads(self.server.stdout.read(size))
        if message.get("method") == "textDocument/publishDiagnostics":
            params = message["params"]
            self.published[params["uri"], params.get("version")] = params["diagnostics"]
        return message

    def notify(self, method: str, params: dict) -> None:
        self.send({"method": method, "params": params})

    def request(self, method: str, params: dict | None) -> object:
        self.next_id += 1
        self.send({"id": self.next_id, "method": method, "params": params})
        while (message := self.receive()).get("id") != self.next_id:
            pass
        if "error" in message:
            raise RuntimeError(message["error"]["message"])
        return message["result"]

    def open(self, name: str, text: str) -> None:
        document = {"uri": self.uri(name), "languageId": "", "version": 1, "text": text}
        self.notify("textDocument/didOpen", {"textDocument": document})

    def change(self, name: str, version: int, changes: list[dict]) -> None:
        document = {"uri": self.uri(name), "version": version}
        self.notify("textDocument/didChange", {"textDocument": document, "contentChanges": changes})

    def close(self, name: str) -> None:
        self.notify("textDocument/didClose", {"textDocument": {"uri": self.uri(name)}})

    def diagnostics(self, name: str, version: int) -> list[dict]:
        key = (self.uri(name), version)
        while key not in self.published:
            self.receive()
        return self.published.pop(key)

    def format(self, name: str) -> list[dict]:
        document = {"uri": self.uri(name)}
        options = {"tabSize": 4, "insertSpaces": True}
        return self.request(
            "textDocument/formatting", {"textDocument": document, "options": options}
        )

    def quit(self) -> str:
        """Ends the session and returns what the server complained about, crashes included."""
        self.request("shutdown", None)
        self.notify("exit", {})
        code = self.server.wait()
        self.log.seek(0)
        return self.log.read().decode() + (f"exit code {code}" if code else "")
