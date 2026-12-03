"""Lit le dictionnaire anglais de Vim (en.utf-8.spl, déjà sur le PC avec Git) et écrit la liste de ses mots."""
import sys

sys.setrecursionlimit(100000)
src, dst = sys.argv[1], sys.argv[2]
data = open(src, "rb").read()
assert data[:8] == b"VIMspell", data[:8]
pos = 9
while True:
    sid = data[pos]
    pos += 1
    if sid == 255:
        break
    pos += 1  # flags
    n = int.from_bytes(data[pos:pos + 4], "big")
    pos += 4 + n

WF_REGION, WF_RARE, WF_BANNED, WF_AFX = 0x01, 0x08, 0x10, 0x20
SHARED = 1 << 40


def read_tree(pos):
    count = int.from_bytes(data[pos:pos + 4], "big")
    pos += 4
    byts = [0] * count
    idxs = [0] * count
    state = {"pos": pos}

    def node(start):
        p = state["pos"]
        n = data[p]
        p += 1
        byts[start] = n
        idx = start + 1
        for _ in range(n):
            c = data[p]
            p += 1
            if c <= 3:
                if c == 0:
                    idxs[idx] = 0
                elif c != 1:
                    c2 = c
                    c = data[p]
                    p += 1
                    if c2 == 3:
                        c |= data[p] << 8
                        p += 1
                    if c & WF_REGION:
                        c |= data[p] << 16
                        p += 1
                    if c & WF_AFX:
                        c |= data[p] << 24
                        p += 1
                    idxs[idx] = c
                    c = 0
                else:
                    ref = int.from_bytes(data[p:p + 3], "big")
                    p += 3
                    idxs[idx] = ref | SHARED
                    c = data[p]
                    p += 1
            byts[idx] = c
            idx += 1
        state["pos"] = p
        for i in range(1, n + 1):
            if byts[start + i] != 0:
                if idxs[start + i] & SHARED:
                    idxs[start + i] &= ~SHARED
                else:
                    idxs[start + i] = idx
                    idx = node(idx)
        return idx

    if count:
        node(0)
    return byts, idxs, state["pos"]


words = set()
for _ in range(2):  # mots en minuscules, puis mots dont la casse compte
    byts, idxs, pos = read_tree(pos)
    if not byts:
        continue
    stack = [(0, b"")]
    while stack:
        start, prefix = stack.pop()
        n = byts[start]
        for i in range(1, n + 1):
            c = byts[start + i]
            if c == 0:
                flags = idxs[start + i]
                if not flags & (WF_RARE | WF_BANNED):
                    try:
                        words.add(prefix.decode("utf-8"))
                    except UnicodeDecodeError:
                        pass
            else:
                stack.append((idxs[start + i], prefix + bytes([c])))

out = sorted(w for w in words if w.isascii() and w.isalpha() and w == w.lower() and len(w) >= 2)
open(dst, "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print(len(words), "mots lus,", len(out), "gardés")
