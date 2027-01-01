"""Windows 11 x64. pip install tiktoken. Build release and place Blood beside it first."""
import ctypes as ct
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

import tiktoken

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "bench"))
import compare as bench

BIN = HERE / "target/release"
BLOOD = BIN / "blood-browser-windows-x64.exe"
AGENT = BIN / "livy-agent.exe"
CASES = [
    ("IANA", "https://www.iana.org/help/example-domains", "registration", "not available for registration or transfer"),
    ("MDN", "https://developer.mozilla.org/en-US/docs/Web/HTTP", "stateless", "does not keep any session data"),
    ("Python", "https://docs.python.org/3/library/json.html", "allow_nan", "ValueError"),
]
k = bench.k32
k.OpenProcess.restype = ct.c_void_p
enc = tiktoken.get_encoding("o200k_base")


def count(s):
    return len(enc.encode_ordinary(s))


def sample(job):
    # PROCESS_MEMORY_COUNTERS_EX2, PrivateWorkingSetSize, 64-bit Windows 11.
    total = n = 0
    for pid in job.tree():
        handle = ct.c_void_p(k.OpenProcess(0x410, 0, pid))
        if not handle:
            continue  # process already gone
        try:
            buf = (ct.c_size_t * 12)()
            if ct.windll.psapi.GetProcessMemoryInfo(handle, buf, ct.sizeof(buf)):
                total += buf[10]
                n += 1
        finally:
            k.CloseHandle(handle)
    return total, n


def measure(cmd, *, track_parent=False):
    # Both commands start suspended. Include all descendants but exclude the
    # measurement and tokenizer processes. Files prevent pipe backpressure.
    job = bench.Browser("livy", str(HERE))
    job.job = k.CreateJobObjectW(None, None)
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        p = subprocess.Popen(cmd, creationflags=4, stdout=out, stderr=err,
                             env=dict(os.environ, LIVY_BENCH_DIGEST="1"))
        try:
            handle = ct.c_void_p(int(p._handle))
            if not k.AssignProcessToJobObject(job.job, handle):
                raise ct.WinError()
            ct.WinDLL("ntdll").NtResumeProcess(handle)
            parent_peak = peak = processes = samples = 0
            start = time.monotonic()
            while p.poll() is None:
                if time.monotonic() - start > 25:
                    raise TimeoutError(cmd)
                if track_parent:
                    buf = (ct.c_size_t * 12)()
                    if ct.windll.psapi.GetProcessMemoryInfo(handle, buf, ct.sizeof(buf)):
                        parent_peak = max(parent_peak, buf[10])
                private, n = sample(job)
                peak = max(peak, private)
                processes = max(processes, n)
                samples += 1
                time.sleep(.002)
            out.seek(0)
            err.seek(0)
            audit = err.read().decode().strip()
            if p.returncode or not peak or processes < (2 if cmd[0] == AGENT else 1):
                raise RuntimeError((cmd, p.returncode, audit, processes))
            raw = out.read().decode().strip()
            stats = dict(peak_bytes=peak, processes=processes, samples=samples, tokens=count(raw))
            if track_parent:
                stats["parent"] = parent_peak
            return raw, audit, stats
        finally:
            if p.poll() is None:
                p.kill()
            k.TerminateJobObject(job.job, 1)
            k.CloseHandle(job.job)
            p.wait()


def main():
    report = []
    for name, url, term, fact in CASES:
        commands = {
            "blood": [BLOOD, "text", "--json", "--no-js", "--block-private-networks",
                      "--timeout-ms", "12000", url],
            "full": [AGENT, "read", "--limit", "250000", url],
            "focus": [AGENT, "read", "--focus", term, url],
        }
        for i in range(3):
            order = list(commands)
            results = {m: measure(commands[m]) for m in order[i:] + order[:i]}
            content = json.loads(results["blood"][0])["content"]
            digest = hashlib.sha256(content.encode()).hexdigest()
            expected = "\n".join(line for line in content.split("\n") if term in line.lower())
            assert fact in expected, (name, "missing reference answer")
            for mode in ("full", "focus"):
                raw, audit, _ = results[mode]
                obj = json.loads(raw)
                assert audit == digest, (name, "different source text")
                assert "next_offset" not in obj
                assert obj["untrusted_text"] == (content if mode == "full" else expected)
            row = dict(site=name, run=i+1, sha256=digest, plain=count(content),
                       matched_plain=count(expected), **{m: r[2] for m, r in results.items()})
            report.append(row)
            print(name, i+1, [(m, round(row[m]["peak_bytes"]/2**20, 2), row[m]["tokens"])
                              for m in commands], flush=True)
    summary = {m: dict(median_peak_mib=round(statistics.median(r[m]["peak_bytes"] for r in report)/2**20, 2),
                       tokens=sum(r[m]["tokens"] for r in report)/3) for m in commands}
    for key in ["plain", "matched_plain"]:
        summary[key] = sum(r[key] for r in report)/3
    print(summary)
    (HERE/"target/ram-tokens.json").write_text(json.dumps(dict(summary=summary, runs=report), indent=2))


if __name__ == "__main__":
    main()
