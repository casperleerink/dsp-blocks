"""The benchmark: agents get the same briefs with and without dsp, then a person compares them blind.

  bench.py start <brief> <model> <with|without>   makes a clean folder and prints the prompt
  bench.py finish <job>                           moves its work to the results
  bench.py guard                                  stops any job process that takes too much memory
  bench.py serve                                  the blind test, on http://localhost:8765
  bench.py score                                  the votes, unblinded
"""

import json, math, os, random, re, shutil, signal, subprocess, sys, time
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
# Outside the repository, so an agent without the tool does not find it.
BENCH = REPO.parent / "dsp-bench"
HOME = BENCH / os.environ.get("ROUND", "round-2")
# What the agent with the tool gets besides the tool: blocks, and programs with their manual.
EXTRAS = BENCH / "extras"
JOBS, RESULTS, RUNS, VOTES = HOME / "jobs", HOME / "results", HOME / "runs.json", HOME / "votes.json"
BRIEFS = json.loads((HERE / "briefs.json").read_text())
LIMIT_MB = 1000


def load(path):
    return json.loads(path.read_text()) if path.exists() else {}


def save(path, value):
    path.write_text(json.dumps(value, indent=2))


def start(brief, model, method):
    job = "job-" + os.urandom(3).hex()
    folder = JOBS / job
    folder.mkdir(parents=True)
    tool = ""
    if method == "with":
        (folder / "tools").mkdir()
        shutil.copy(REPO / "target/release/dsp", folder / "tools/dsp-bin")
        # The toolchain that has the wasm target, as after the install steps in the README.
        wrapper = folder / "tools/dsp"
        wrapper.write_text('#!/bin/sh\nRUSTUP_TOOLCHAIN=1.98.1 exec "$(dirname "$0")/dsp-bin" "$@"\n')
        wrapper.chmod(0o755)
        (folder / "tools/SKILL.md").write_text((REPO / "skill/SKILL.md").read_text() + (EXTRAS / "skill.md").read_text())
        shutil.copytree(EXTRAS / "blocks", folder / "blocks")
        for extra in (EXTRAS / "tools").iterdir():
            shutil.copy(extra, folder / "tools")
        tool = "\nThe `dsp` command line tool is there for you, at `tools/dsp`. Read `tools/SKILL.md` before you start.\n"
    save(RUNS, load(RUNS) | {job: {"brief": brief, "model": model, "method": method, "started": time.time()}})
    print(f"""{BRIEFS[brief]["text"]}

Deliver `{BRIEFS[brief]["file"]}`{" (48 kHz stereo)" if BRIEFS[brief]["file"].endswith(".wav") else ""} in `{folder}`. Make it as good as you can: a person will listen to it.
{tool}
- Go to that folder first and work only there. Do not look at other folders or projects on this machine, also not the one you start in.
- Make every sound yourself, with code. No downloaded samples or soundfonts, no AI audio service. Any language or library is fine; install packages only inside the folder.
- The machine has little memory. Run one heavy process at a time and keep it under {LIMIT_MB} MB, or it is stopped.
- Do it yourself, without subagents, and do not ask questions.

Keep the source next to the result. End with at most six lines: how you made it, what was hard, and what would have helped you make it better.""")


def finish(job):
    run = load(RUNS)[job]
    result = JOBS / job / BRIEFS[run["brief"]]["file"]
    if not result.exists():
        sys.exit(f"{result} is missing")
    RESULTS.mkdir(exist_ok=True)
    save(RUNS, load(RUNS) | {job: run | {"minutes": round((time.time() - run["started"]) / 60, 1)}})
    shutil.move(JOBS / job, RESULTS / job)
    print(RESULTS / job)


def guard():
    while True:
        for process in Path("/proc").glob("[0-9]*"):
            try:
                inside = Path(os.readlink(process / "cwd")).is_relative_to(JOBS)
                name = (process / "comm").read_text().strip()
                megabytes = int((process / "statm").read_text().split()[1]) * 4096 / 1e6
            except OSError:
                continue
            if inside and megabytes > LIMIT_MB and name not in ("claude", "codex", "t3"):
                os.kill(int(process.name), signal.SIGKILL)
                print(f"stopped {name} at {megabytes:.0f} MB", flush=True)
        available = int(re.search(r"MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text())[1]) / 1000
        if available < 500:
            print(f"only {available:.0f} MB free", flush=True)
        time.sleep(2)


def pairs():
    """Every brief and model, with the two versions in an order that stays the same but tells nothing."""
    found = {}
    for job, run in load(RUNS).items():
        if (RESULTS / job).exists():
            found.setdefault((run["brief"], run["model"]), {})[run["method"]] = job
    both = [(key, jobs) for key, jobs in found.items() if len(jobs) == 2]
    order = random.Random("".join(sorted(job for _, jobs in both for job in jobs.values())))
    order.shuffle(both)
    both.sort(key=lambda pair: list(BRIEFS).index(pair[0][0]))
    return [(key, order.sample(sorted(jobs.values()), 2)) for key, jobs in both]


def loudness(job):
    """LUFS, of the take in `live.wav` for a live sound."""
    folder = RESULTS / job
    wav = next(path for name in ("sound.wav", "live.wav") if (path := folder / name).exists())
    text = subprocess.run([REPO / "target/release/dsp", "measure", wav], capture_output=True, text=True, check=True).stdout
    return float(re.search(r"loudness (-?[\d.]+)", text)[1])


def serve():
    tests = []
    for (brief, _), jobs in pairs():
        levels = [loudness(job) for job in jobs]
        # The louder one always seems better, so turn it down to the other.
        gains = [10 ** ((min(levels) - level) / 20) for level in levels]
        tests.append({"title": BRIEFS[brief]["title"], "text": BRIEFS[brief]["text"].split("Write `live.js`")[0],
                      "loop": brief == "underwater", "live": brief == "hover",
                      "versions": [{"url": f"/{job}/{BRIEFS[brief]['file']}", "job": job, "gain": gain}
                                   for job, gain in zip(jobs, gains)]})

    class Handler(SimpleHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/":
                page = (HERE / "blind.html").read_text().replace("__TESTS__", json.dumps(tests)).replace("__VOTES__", json.dumps(load(VOTES)))
                self.reply(page.encode(), "text/html; charset=utf-8")
            else:
                super().do_GET()

        def do_POST(self):
            save(VOTES, json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.reply(b"", "text/plain")

        def reply(self, body, kind):
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    Handler.extensions_map = SimpleHTTPRequestHandler.extensions_map | {".wasm": "application/wasm", ".js": "text/javascript"}
    print("http://localhost:8765", flush=True)
    ThreadingHTTPServer(("127.0.0.1", 8765), partial(Handler, directory=RESULTS)).serve_forever()


def score():
    runs, votes, won, lost = load(RUNS), load(VOTES), 0, 0
    for (brief, model), jobs in pairs():
        vote = votes.get("+".join(jobs), {})
        choice = runs[vote["job"]]["method"] if vote.get("job") else vote.get("same") and "same" or "-"
        won, lost = won + (choice == "with"), lost + (choice == "without")
        print(f"{brief:11}{model:8}{choice:9}{vote.get('note', '')}")
    chance = sum(math.comb(won + lost, k) for k in range(max(won, lost), won + lost + 1)) / 2 ** (won + lost) * 2
    print(f"with {won}, without {lost}. Chance of a split like this from luck alone: {min(chance, 1):.0%}")


if __name__ == "__main__":
    command, *rest = sys.argv[1:] or ["help"]
    commands = {"start": start, "finish": finish, "guard": guard, "serve": serve, "score": score}
    if command not in commands:
        sys.exit(__doc__)
    commands[command](*rest)
