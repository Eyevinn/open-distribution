"""Print BGRA values at known points of a 1920x1080 frame of the test graphic."""
import sys

WIDTH, HEIGHT = 1920, 1080
POINTS = {"empty": (10, 10), "opaque red": (200, 150), "50% red": (500, 150)}

for path in sys.argv[1:]:
    data = open(path, "rb").read()
    if len(data) != WIDTH * HEIGHT * 4:
        print(f"{path}: unexpected size {len(data)}")
        continue
    values = {k: tuple(data[(y * WIDTH + x) * 4:][:4]) for k, (x, y) in POINTS.items()}
    print(path, values)
