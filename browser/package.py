"""Build the extension for both browsers: folders to load and ZIP files."""
import gzip
import json
from pathlib import Path
import re
import shutil
from zipfile import ZipFile, ZIP_DEFLATED

root = Path(__file__).resolve().parents[1]
source = root / "browser/chrome"
page = root / "crates/server/seite"
fonts = root / "crates/desktop/assets"
out = root / "dist"
files = {f.name: f.read_bytes() for f in source.iterdir() if f.name != "manifest.json"}
for name in ["worker.js", "vault.js", "texte.js", "teile.js", "style.css"]:
    files[name] = (page / name).read_bytes()
files["vault_bg.wasm"] = gzip.decompress((page / "vault_bg.wasm.gz").read_bytes())
for name in re.findall(r"url\(([\w-]+\.ttf)\)", files["style.css"].decode()):
    files[name] = (fonts / name).read_bytes()
manifest = json.loads((source / "manifest.json").read_text())
manifest["version"] = re.search(r'^version = "(.+)"', (root / "Cargo.toml").read_text(), re.M)[1]
for target in ["chrome", "firefox"]:
    if target == "firefox":
        # Without a hidden document the vault cannot stay open there. It asks the app.
        del manifest["key"], manifest["minimum_chrome_version"]
        manifest["permissions"].remove("offscreen")
        manifest["background"] = {"scripts":["background.js"]}
        manifest["browser_specific_settings"] = {"gecko":{
            "id":"vault@wyrmtools.local",
            "strict_min_version":"140.0",
            "data_collection_permissions":{"required":["none"]}
        }}
    folder = out / f"WyrmVault-Browser-{target}"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    (folder / "manifest.json").write_text(json.dumps(manifest, indent=2))
    for name, data in files.items():
        (folder / name).write_bytes(data)
    with ZipFile(f"{folder}.zip", "w", ZIP_DEFLATED) as archive:
        for f in sorted(folder.iterdir()):
            archive.write(f, f"{folder.name}/{f.name}")
