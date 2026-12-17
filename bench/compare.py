"""Compares lightocr with pdftotext over local PDFs. Prints counts only, never content.

python3 bench/compare.py [--ocr] FILE...
"""
import collections, re, subprocess, sys

READ = "target/release/examples/read"
flags = [a for a in sys.argv[1:] if a == "--ocr"]
words = lambda s: collections.Counter(re.findall(r"[^\W_]+", s))
MONTH = (r"(?:ene(?:ro)?|jan(?:uary)?|feb(?:rero|ruary)?|mar(?:zo|ch)?|abr(?:il)?|apr(?:il)?|mayo?|jun(?:io|e)?|jul(?:io|y)?"
         r"|ago(?:sto)?|aug(?:ust)?|sep(?:t|tiembre|tember)?|oct(?:ubre|ober)?|nov(?:iembre|ember)?|dic(?:iembre)?|dec(?:ember)?)")
DATE = re.compile(
    r"(?<!\d)(?:\d{1,2}[/.-]\d{1,2}[/.-](?:\d{4}|\d{2})|\d{4}[/.-]\d{1,2}[/.-]\d{1,2})(?!\d)"
    rf"|(?<!\d)\d{{1,2}}(?:st|nd|rd|th|º|°)?[\s/.-]*(?:de\s+)?{MONTH}\b\.?(?:[\s/.,-]*(?:del?\s+)?(?:20)?\d{{2}}(?!\d))?"
    rf"|(?<!\d)\d{{1,2}}{MONTH}(?:20)?\d{{2}}(?!\d)"
    rf"|\b{MONTH}\.?[\s/.-]*\d{{1,2}}(?:st|nd|rd|th)?(?:[\s,/.-]+20\d{{2}})?(?!\d)"
    rf"|\b{MONTH}\.?[\s/.,-]*(?:del?\s+)?20\d{{2}}(?!\d)", re.I)
# Layout only changes the spacing, so dates are compared without it.
dates = lambda s: collections.Counter(re.sub(r"\s+", "", d).lower() for d in DATE.findall(s))
percents = lambda s: collections.Counter(re.findall(r"\d+(?:[.,]\d+)?%", re.sub(r"\s+%", "%", s)))

def recall(a, b):
    total = sum(a.values())
    return f"{sum((a & b).values())}/{total}" if total else "-"

totals = collections.Counter()
for i, path in enumerate(a for a in sys.argv[1:] if a != "--ocr"):
    ref = subprocess.run(["pdftotext", "-layout", path, "-"], capture_output=True, text=True).stdout
    try:
        run = subprocess.run([READ, *flags, path], capture_output=True, text=True, timeout=300)
    except subprocess.TimeoutExpired:
        print(i, "TIMEOUT"); continue
    pages = re.findall(r" p\d+ (Text|Ocr|Mixed) (\S+)", run.stderr)
    kinds = collections.Counter(k for k, _ in pages)
    state = "ok" if run.returncode == 0 else f"exit {run.returncode}"
    print(i, state, dict(kinds), "words", recall(words(ref), words(run.stdout)), "extra", sum((words(run.stdout) - words(ref)).values()),
          "dates", recall(dates(ref), dates(run.stdout)), "pct", recall(percents(ref), percents(run.stdout)))
    for kind, find in (("dates", dates), ("pct", percents)):
        a, b = find(ref), find(run.stdout)
        totals[kind] += sum(a.values()); totals[kind + " lost"] += sum((a - b).values())
    totals["files"] += 1; totals["no text in pdftotext"] += not ref.strip()
print(dict(totals))
