"""Check the generated review against source. Use --browser for offline UI checks."""

import argparse
from pathlib import Path

from render_tracker import BASELINE, CHECKLIST, parse, render


def check(folder, browser):
    raw = CHECKLIST.read_bytes()
    source = raw.decode("utf-8").replace("\r\n", "\n")
    groups, rows = parse(source)
    for key in rows:
        area, number = key.split("-")
        if int(number) > BASELINE.get(area, 0):
            raise ValueError(f"Register {key} with render_tracker.py --extend.")
    manifest = folder / "Production checklist.md"
    page = folder / "Feature tracker.html"
    if manifest.read_bytes() != raw or page.read_bytes() != render(source).encode(
        "utf8"
    ):
        raise ValueError("Stale production checklist or HTML review. Regenerate both.")
    if not browser:
        return
    from playwright.sync_api import sync_playwright

    with sync_playwright() as pw:
        import os

        b = pw.chromium.launch(
            channel=os.getenv("LOGICCUT_BROWSER_CHANNEL", "chrome"), headless=True
        )
        p = b.new_page(viewport={"width": 1180, "height": 822})
        p.set_content(page.read_text(encoding="utf8"))
        assert p.locator("[data-area]").count() == len(rows)
        assert p.locator("#area option").count() == len(groups) + 1
        for w in [1180, 360]:
            p.set_viewport_size({"width": w, "height": 822})
            p.locator("#reset").click()
            assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
            p.locator("#area").select_option("GEN")
            assert p.locator("[data-area]:visible").count() >= 32
            p.locator("#query").fill("lip sync")
            assert p.locator("[data-area]:visible").count() >= 1
            p.locator("#expand").click()
            assert p.locator("[open]:visible").count() >= 1
            assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
            p.locator("#query").fill("nonsensenomatches")
            assert p.locator("#empty").is_visible()
            p.locator("#reset").click()
            p.locator("#priority").select_option("P0")
            assert p.locator("[data-area]:visible").count() == sum(
                r["priority"] == "P0" for r in rows.values()
            )
            assert p.locator("[data-priority=P1]:visible").count() == 0
            p.locator("#reset").click()
            p.locator("#state").select_option("Checked")
            assert p.locator("[data-area]:visible").count() == sum(
                r["status"] == "Checked" for r in rows.values()
            )
            p.locator("#reset").click()
            p.keyboard.press("/")
            assert p.locator("#query").evaluate("el=>el===document.activeElement")
            p.keyboard.type("sc-08")
            assert p.locator("[data-area]:visible").count() == 1
            p.keyboard.press("Escape")
            assert p.locator("[data-area]:visible").count() == len(rows)
            p.locator("#query").fill("sc-08")
            p.locator("#SC-08 summary").focus()
            p.keyboard.press("Enter")
            assert p.locator("#SC-08 details").evaluate("d=>d.open")
            assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
            p.locator("#reset").click()
        b.close()
    print(
        f"Checked the same {len(rows)} features in Markdown and HTML, keyboard and filters at desktop and phone widths."
    )


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    cli.add_argument("--browser", action="store_true")
    args = cli.parse_args()
    if not __debug__:
        raise RuntimeError("Use a Python interpreter with assertions enabled.")
    check(args.folder, args.browser)
