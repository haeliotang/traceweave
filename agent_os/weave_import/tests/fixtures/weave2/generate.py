#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Makes the containers of this directory with the vector tools of Hyphaweave 2.0.0.

    python3 generate.py <hyphaweave checkout at b8f313a>/tools/v2

Needs PyCryptodome 4.8.0, like those tools. The keys are public test keys derived from
published names; never use them. The output is deterministic.
"""

import hashlib
import json
import shutil
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(sys.argv[1]).resolve()))

import build as b  # noqa: E402
import harness  # noqa: E402
from common import canon, manifest_digest  # noqa: E402

HERE = Path(__file__).resolve().parent
V1 = HERE.parent / "hyphaweave-7353a1f/vectors/container/l0-minimal/container/manifest.json"

alice = b.inception("alice", "human", "control record manifest")
bob = b.inception("bob", "organization", "control record manifest")
# The thief has alice's control key and makes a rotation with it; alice answers with her recovery key.
stolen = b.rotation(alice, "record manifest", "-thief")
recovered = b.recovery(alice)
# Keys that no log declares.
stranger = b.key("nobody/record")
self_made = b.rotation(alice, "control record manifest", "-nobody", signers=[b.key("nobody/control")])

agent = b.inception("agent", "agent")
agent_next = b.rotation(agent)
permit = b.grant(alice, agent)
work = b.note(agent, "work", grant=permit)
ended = b.revoke(alice, permit, b.WHEN, cause="compromised")

plain = b.note(alice, "first")
erased_note = b.note(alice, "to-erase")
proof = b.erasure(alice, erased_note)
broken = b.note(bob, "broken")
broken["sigs"][0]["value"] = broken["sigs"][0]["value"][::-1]


def link(files):
    return files["manifest.json"], manifest_digest(files["manifest.json"])


first = b.pack([alice.record, plain], alice)
v1 = V1.read_bytes()
v1_digest = "sha256:" + hashlib.sha256(b"weave-record/1/manifest-digest\n" + v1.rstrip(b"\n")).hexdigest()

CONTAINERS = {
    # a chain of alice
    "first": first,
    "second": b.pack([alice.record, b.note(alice, "second")], alice, previous=link(first)),
    "second-fork": b.pack([alice.record, b.note(alice, "other")], alice, previous=link(first)),
    "first-stamped": b.stamp(first, [{}]),
    "after-v1": b.pack([alice.record, plain], alice, previous=(v1, v1_digest),
                       manifest={"origin": {"instance": alice.who, "project": "example"}}),
    # a stolen control key
    "thief": b.pack([alice.record, stolen.record, b.note(stolen, "forged")], stolen),
    "recovery": b.pack([bob.record, alice.record, recovered.record, b.note(bob, "carrier")], bob),
    "recovery-spoiled": b.pack([bob.record, alice.record, recovered.record, broken], bob),
    # the two attacks of S-20 in the form of version 2
    "s20-undeclared-key": b.pack(
        [alice.record, b.note(alice, "fake", signers=[(alice.who, alice.digest, stranger)])], alice),
    "s20-rotation-by-undeclared-key": b.pack(
        [alice.record, self_made.record, b.note(self_made, "fake")], self_made),
    # only the publisher vouches for the human
    "container-only-human": b.pack([bob.record, b.note(alice, "stated", sign=False, stage="proposed")], bob),
    # a grant, work under it, and its revocation
    "granted": b.pack([bob.record, alice.record, agent.record, permit, work], bob),
    "revoked": b.pack([bob.record, alice.record, agent.record, permit, ended], bob),
    "revoked-spoiled": b.pack([bob.record, alice.record, agent.record, permit, ended, broken], bob),
    "agent-log-spoiled": b.pack([bob.record, alice.record, permit, agent.record, agent_next.record, broken], bob),
    "erased": b.pack([alice.record, b.placeholder(erased_note, proof), proof], alice),
}


def write(name, files):
    target = HERE / name
    shutil.rmtree(target, ignore_errors=True)
    for path, data in files.items():
        (target / path).parent.mkdir(parents=True, exist_ok=True)
        (target / path).write_bytes(data)


for name, files in CONTAINERS.items():
    write(name, files)
(HERE / "second.zip").write_bytes(b.zip_bytes(CONTAINERS["second"].items()))
(HERE / "policy.json").write_bytes(canon(harness.policy([alice, bob])))
(HERE / "pins.json").write_text(json.dumps({"alice": alice.who, "bob": bob.who, "agent": agent.who,
    "alice_recovery": recovered.digest}, indent=1, sort_keys=True) + "\n")
skip = {"generate.py", "README.md", "SHA256SUMS"}
sums = [
    "%s  %s\n" % (hashlib.sha256(path.read_bytes()).hexdigest(), path.relative_to(HERE))
    for path in sorted(HERE.rglob("*")) if path.is_file() and path.name not in skip
]
(HERE / "SHA256SUMS").write_text("".join(sums))
