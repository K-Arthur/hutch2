"""A small VT100 screen model for driving a full-screen terminal app in a smoke test.

Handles what crossterm-style renderers emit: printing, cursor moves (CUP/CUU/CUD/
CUF/CUB/CHA/VPA), erases (ED/EL), carriage return and line feed. Colours,
modes and OSC strings are parsed and ignored. Wide glyphs count as one cell,
which holds for the box-drawing and block characters Hutch's TUI uses.
"""
from __future__ import annotations

import re

_CSI = re.compile(r"\x1b\[([0-9;?:]*)([ -/]*)([@-~])")
_OSC = re.compile(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)")
_ESC2 = re.compile(r"\x1b[()#][0-9A-Za-z]|\x1b[=>78MDEc]")


class Screen:
    def __init__(self, cols: int, rows: int) -> None:
        self.cols, self.rows = cols, rows
        self.cells = [[" "] * cols for _ in range(rows)]
        self.row = 0
        self.col = 0
        self._tail = ""

    def feed(self, data: bytes) -> None:
        text = self._tail + data.decode("utf-8", errors="replace")
        self._tail = ""
        i = 0
        while i < len(text):
            ch = text[i]
            if ch == "\x1b":
                nxt = text[i + 1 : i + 2]
                if nxt == "[":
                    m = _CSI.match(text, i)
                    if not m:
                        self._tail = text[i:]
                        return
                    self._csi(m.group(1), m.group(3))
                    i = m.end()
                    continue
                if nxt == "]":
                    m = _OSC.match(text, i)
                    if not m:
                        self._tail = text[i:]
                        return
                    i = m.end()
                    continue
                m = _ESC2.match(text, i)
                if m:
                    i = m.end()
                    continue
                if i + 1 >= len(text):
                    self._tail = text[i:]
                    return
                i += 2
                continue
            if ch == "\r":
                self.col = 0
            elif ch == "\n":
                self.row = min(self.rows - 1, self.row + 1)
            elif ch == "\b":
                self.col = max(0, self.col - 1)
            elif ch >= " ":
                self._put(ch)
            i += 1

    def _put(self, ch: str) -> None:
        if self.col >= self.cols:
            self.col = 0
            self.row = min(self.rows - 1, self.row + 1)
        self.cells[self.row][self.col] = ch
        self.col += 1

    def _csi(self, params: str, final: str) -> None:
        if params.startswith("?"):
            return
        nums = [int(p) if p.isdigit() else 0 for p in params.replace(":", ";").split(";")] if params else []
        first = nums[0] if nums and nums[0] else 1
        if final in "Hf":
            r = (nums[0] if len(nums) > 0 and nums[0] else 1) - 1
            c = (nums[1] if len(nums) > 1 and nums[1] else 1) - 1
            self.row = min(max(r, 0), self.rows - 1)
            self.col = min(max(c, 0), self.cols - 1)
        elif final == "A":
            self.row = max(0, self.row - first)
        elif final == "B":
            self.row = min(self.rows - 1, self.row + first)
        elif final == "C":
            self.col = min(self.cols - 1, self.col + first)
        elif final == "D":
            self.col = max(0, self.col - first)
        elif final == "G":
            self.col = min(max(first - 1, 0), self.cols - 1)
        elif final == "d":
            self.row = min(max(first - 1, 0), self.rows - 1)
        elif final == "J":
            mode = nums[0] if nums else 0
            if mode == 2 or mode == 3:
                self.cells = [[" "] * self.cols for _ in range(self.rows)]
            elif mode == 0:
                self._erase_line(self.col, self.cols)
                for r in range(self.row + 1, self.rows):
                    self.cells[r] = [" "] * self.cols
            elif mode == 1:
                for r in range(self.row):
                    self.cells[r] = [" "] * self.cols
                self._erase_line(0, self.col + 1)
        elif final == "K":
            mode = nums[0] if nums else 0
            if mode == 0:
                self._erase_line(self.col, self.cols)
            elif mode == 1:
                self._erase_line(0, self.col + 1)
            else:
                self._erase_line(0, self.cols)

    def _erase_line(self, start: int, end: int) -> None:
        for c in range(start, min(end, self.cols)):
            self.cells[self.row][c] = " "

    def text(self) -> str:
        return "\n".join("".join(row).rstrip() for row in self.cells)
