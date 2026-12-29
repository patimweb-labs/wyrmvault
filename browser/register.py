"""Install or remove the native messaging manifest for the current user."""
import argparse
import json
from pathlib import Path
import sys

NAME = "dev.patimweb.wyrmvault"
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("browser", choices=["chrome", "chromium", "firefox"])
group = parser.add_mutually_exclusive_group(required=True)
group.add_argument("--app", type=Path)
group.add_argument("--remove", action="store_true")
args = parser.parse_args()
firefox = args.browser == "firefox"
home = Path.home()
if sys.platform == "win32":
    import winreg
    base = home / ".wyrmvault" / args.browser
    vendor = {"chrome": r"Google\Chrome", "chromium": "Chromium", "firefox": "Mozilla"}[args.browser]
    registry = rf"Software\{vendor}\NativeMessagingHosts\{NAME}"
elif sys.platform == "darwin":
    base = home / "Library/Application Support" / {
        "chrome":"Google/Chrome", "chromium":"Chromium", "firefox":"Mozilla"
    }[args.browser] / "NativeMessagingHosts"
else:
    base = home / ".mozilla/native-messaging-hosts" if firefox else (
        home / ".config" / ("google-chrome" if args.browser == "chrome" else "chromium") / "NativeMessagingHosts"
    )
path = base / (NAME + ".json")
if args.remove:
    if sys.platform == "win32":
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry)
        except FileNotFoundError:
            pass
    path.unlink(missing_ok=True)
else:
    app = args.app.resolve(strict=True)
    if not app.is_file():
        parser.error("Expected an executable file")
    manifest = dict(name=NAME, description="WyrmVault", type="stdio", path=str(app))
    if firefox:
        manifest["allowed_extensions"] = ["vault@wyrmtools.local"]
    else:
        manifest["allowed_origins"] = ["chrome-extension://jciniokbphmjgglbogfmnmdldajhjekn/"]
    base.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    if sys.platform == "win32":
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry) as key:
            winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(path))
print(path)
