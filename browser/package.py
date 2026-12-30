"""Build both unpacked-store ZIP files from one source."""
import json
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

source = Path(__file__).resolve().parent / "chrome"
out = source.parents[1] / "dist"
out.mkdir(exist_ok=True)
manifest = json.loads((source / "manifest.json").read_text())
for target in ["chrome", "firefox"]:
    if target == "firefox":
        del manifest["key"]
        manifest["background"] = {"scripts":["worker.js"]}
        manifest["browser_specific_settings"] = {"gecko":{
            "id":"vault@wyrmtools.local",
            "strict_min_version":"140.0",
            "data_collection_permissions":{"required":["none"]}
        }}
    with ZipFile(out / f"wyrmvault-{target}.zip", "w", ZIP_DEFLATED) as archive:
        archive.writestr("manifest.json", json.dumps(manifest, indent=2))
        for name in ["popup.html", "popup.css", "popup.js", "worker.js", "passkey-page.js", "passkey-link.js", "icon.png"]:
            archive.write(source / name, name)
