"""Place previous build at target/release/before.exe, next to the new one and Blood."""
import hashlib
import json
import statistics
import compare_ram as c

OLD = c.BIN / "before.exe"
CASES = [(name, url, term) for name, url, term, _ in c.CASES]
CASES += [("PNG", "https://www.w3.org/TR/PNG/", "image")]
rows = []


def run():
    for name, url, term in CASES:
        for mode, flags in [("full", ["--limit","250000"]), ("focus", ["--focus",term])]:
            for i in range(4):
                pair = {}
                reference = None
                for exe in ([OLD, c.AGENT] if i % 2 == 0 else [c.AGENT, OLD]):
                    raw, digest, stats = c.measure([exe, "read", *flags, url], track_parent=True)
                    assert stats["processes"] >= 2 and stats["parent"] and digest
                    if reference is not None:
                        assert reference == (raw, digest), (name, mode, i)
                    reference = raw, digest
                    pair["before" if exe == OLD else "after"] = stats
                rows.append(dict(site=name, mode=mode, run=i, digest=digest, **pair))
            print(name, mode, summary(rows[-4:]),flush=True)


def summary(data):
    return {k:[round(statistics.median(r[v][k] for r in data)/2**20,3)
               for v in ("before","after")] for k in ("peak_bytes","parent")}


if __name__ == "__main__":
    run()
    print("original pages", summary(rows[:-8]), "all", summary(rows))
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in (OLD,c.AGENT)]
    (c.HERE/"target/versions.json").write_text(json.dumps(dict(hashes=hashes, rows=rows),indent=2))
