#!/usr/bin/env python3
"""Frames by hand: what the host answers to a panic, an unknown step, time travel, and two cases at the same time."""
import socket
def case():
    s = socket.socket(socket.AF_UNIX); s.connect("/tmp/bridge-host.sock"); f = s.makefile("rw")
    def ask(frame):
        f.write(frame + "\n"); f.flush(); answer = f.readline().rstrip()
        words = answer.split(" ")
        if words[0] == "!" and len(words) > 4:
            text = next((w for w in words[4:] if w[0] in "su"), "")
            answer = "! " + (bytes.fromhex(text[1:]).decode() if text[:1] == "s" else text[1:])[:160]
        print(f"{frame:32} -> {answer[:200]!r}"); return answer
    return ask
one, two = case(), case()
one("factory uAda "); one("count "); two("count ")
one("unknown "); one("get_json u/broken "); one("get_json u/me ")
one("visit u/ "); one("see uNope "); one("text u#result ")
before = one("now "); one("travel i3600 "); after = one("now "); two("now ")
assert int(after[1:]) - int(before[1:]) >= 3600
