"""Describe a signed Cometa app to Xcode for Developer ID distribution."""

import datetime
import plistlib
import subprocess
import sys
from pathlib import Path


def describe(archive: Path, identity: str, options: Path):
    relative = "Applications/Cometa.app"
    app = archive / "Products" / relative
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    signature = subprocess.check_output(
        ["codesign", "-dv", "--verbose=4", str(app)],
        stderr=subprocess.STDOUT,
        text=True,
    ).splitlines()
    signer = next(s for s in signature if s.startswith("Authority=Developer ID Application:"))
    team = next(s for s in signature if s.startswith("TeamIdentifier=")).split("=", 1)[1]
    properties = {
        key: info[key]
        for key in ("CFBundleIdentifier", "CFBundleShortVersionString", "CFBundleVersion")
    }
    properties.update(
        ApplicationPath=relative,
        Architectures=["arm64"],
        SigningIdentity=signer.split("=", 1)[1],
        Team=team,
    )
    metadata = dict(
        ArchiveVersion=2,
        ApplicationProperties=properties,
        CreationDate=datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None),
        Name="Cometa",
        SchemeName="Cometa",
    )
    upload = dict(
        method="developer-id",
        destination="upload",
        signingStyle="manual",
        signingCertificate=identity,
        teamID=team,
        manageAppVersionAndBuildNumber=False,
        stripSwiftSymbols=False,
        uploadSymbols=False,
    )
    (archive / "Info.plist").write_bytes(plistlib.dumps(metadata))
    options.write_bytes(plistlib.dumps(upload))


if __name__ == "__main__":
    describe(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
