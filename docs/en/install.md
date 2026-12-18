# Install and update Cometa

[Documentation](README.md) · [Castellano](../instalar.md)

These downloads are for **Cometa 1.10.0**. See the [release notes](../../CHANGELOG.md) for other versions.

## Mac with Apple Silicon

On **macOS 14 or later**, download [Cometa-macOS-arm64.zip](https://github.com/josete734/cometa/releases/download/v1.10.0/Cometa-macOS-arm64.zip). Extract the ZIP, drag `Cometa.app` to **Applications** or `~/Applications` and open it there. The app is signed with Developer ID and notarized by Apple. You don’t need Rust or Homebrew. See the [Mac guide](../macos.md) or the [manual](https://josete734.github.io/cometa/manual/#install).

## Windows x64 installer

Download [Cometa-Setup-x64.exe](https://github.com/josete734/cometa/releases/download/v1.10.0/Cometa-Setup-x64.exe), quit Cometa if running and run Setup. It installs the matching FFmpeg and ONNX Runtime libraries for your user account and adds Cometa to Start. Run Setup again to repair missing files. Uninstall it from Windows Settings under Installed apps.

**Missing component on Windows 11?** The separate `cometa.exe` is for the updater. Use Setup or extract the entire portable ZIP into a new folder. If the problem persists, record the exact missing file name and Windows version. Avoid third-party DLL downloads.

**Microsoft Visual C++ x64** · If the runtime is missing or outdated, Setup asks before downloading it from Microsoft. This step requires internet access and may need administrator approval. Before using the ZIP offline, install [Microsoft Visual C++ x64](https://aka.ms/vc14/vc_redist.x64.exe) on the destination PC.

## Portable option

Download [Cometa-Windows-x64.zip](https://github.com/josete734/cometa/releases/download/v1.10.0/Cometa-Windows-x64.zip) and its [SHA-256 file](https://github.com/josete734/cometa/releases/download/v1.10.0/Cometa-Windows-x64.zip.sha256). Keep their original names. Open PowerShell in the folder containing both files and paste the whole block at once.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $folder = '.\Cometa'
    $zip = '.\Cometa-Windows-x64.zip'
    $expected = (Get-Content -LiteralPath "$zip.sha256" -TotalCount 1).Split(' ')[0]
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
    $dest = New-Item -ItemType Directory -Path $folder -ErrorAction Stop
    Expand-Archive -LiteralPath $zip -DestinationPath $dest.FullName -ErrorAction Stop
    Start-Process -FilePath (Join-Path $dest.FullName 'cometa.exe') -WorkingDirectory $dest.FullName
}
```

The block creates a new `Cometa` folder. If it already exists or extraction fails, the block stops before launching the app. For another copy or a retry, change `$folder` to an unused name such as `'.\Cometa-2'` and run the whole block again. Leave your existing installation intact.

The portable ZIP contains the matching FFmpeg libraries and ONNX Runtime for CPU. For optional models, open **F2 → Model store**. You can [download 21 weights across 11 models](use.md#local-vision) or import the BAMBI thermal model from a local ONNX file. Keep the files together in a writable folder.

## Standalone executable for existing Windows installations

The Windows release includes `cometa.exe`, its SHA-256 file and a detached Ed25519 signature (`cometa.exe.sha256.sig`). For manual setup, put the executable and its matching FFmpeg DLLs together in a new folder.

### Manual setup

1. Download `cometa.exe` and `cometa.exe.sha256` from the [1.10.0 release](https://github.com/josete734/cometa/releases/tag/v1.10.0).
2. Verify the checksum in PowerShell before running the executable.

   ```powershell
   & {
       $ErrorActionPreference = 'Stop'
       $expected = (Get-Content -LiteralPath .\cometa.exe.sha256 -TotalCount 1).Split(' ')[0]
       $actual = (Get-FileHash -LiteralPath .\cometa.exe -Algorithm SHA256).Hash
       if ($actual -ne $expected) { throw 'Checksum mismatch' }
       'SHA-256 OK'
   }
   ```

3. Use the Windows x64 shared GPL build of FFmpeg pinned for the current release: the [BtbN FFmpeg 9.1 archive](https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-12-10-15-30/ffmpeg-n9.1-34-g0cad0744d7-win64-gpl-shared-9.1.zip). Copy the DLLs from its `bin` folder next to `cometa.exe`. The [release workflow](https://github.com/josete734/cometa/blob/main/.github/workflows/build-artifact.yml) records the archive's checksum.
4. Run `.\cometa.exe --demo` in PowerShell from the new folder to try the flight deck without hardware. The app opens fullscreen on Windows. Press **F11** to switch to a window.

Windows SmartScreen may show a prompt because the executable lacks an Authenticode signature. Both the ZIP and the EXE have an Ed25519 signature over their checksum file. Since 1.0.4 its second line identifies the release version. The updater verifies the signature and the expected file and version before replacing the EXE.

For a manual installation, add ONNX Runtime for CPU or its DirectML build with the matching DirectML library. Cometa ships without models: download them in the app from the **Model store** (F2), which creates a `models` folder next to the executable. See [Local Vision setup](use.md#local-vision) for paths.

## Check the installation

The Windows app uses a graphical interface. Open PowerShell in the new folder containing `cometa.exe` and run this block to wait for the self-test and capture its output.

```powershell
Start-Process .\cometa.exe -ArgumentList '--selftest' -Wait -NoNewWindow `
  -RedirectStandardOutput selftest.txt
Get-Content .\selftest.txt
```

Read the individual results for video, Wi-Fi, Vision and other components. The exit code covers local UDP loopback and video conversion. **OK LOCAL** leaves the drone link, flight telemetry and live video untested.

## Update from the app

Open **Settings › System › Updates** to check GitHub for a new build.

**Mac** · To update manually, disconnect and quit Cometa, extract the new Mac ZIP and replace `Cometa.app` in the same folder. [See the Mac guide](../macos.md).

**Windows** · If you are upgrading from 0.5.0, whose interface is in Spanish, **Actualizaciones** and **Acerca de** are directly under **Ajustes**. Since 1.0.0, the updater verifies the Ed25519 signature of the checksum file before comparing the executable with its SHA-256. A manual hash comparison alone checks file integrity. The updater replaces the executable only. Use the matching DLLs if a release changes them.

If updating or restarting is unavailable, check the message below the button. Stop recording, close external video or the USB bench, exit the demo and finish any active or pending connection. An inactive connection error by itself does not prevent an update.

If the update fails, follow the ZIP instructions above with a new folder name. Keep the previous folder until you have checked the new copy.

**Settings › System › About** shows the installed version, detected libraries and models, and data directories. GitHub builds also show the commit. You can turn off checks at startup under **Check at startup**.

## Build from source

For a local `Cometa.app` build on Apple Silicon, follow the [Mac build instructions](../macos.md#install-from-source). The commands below build only the command-line executable. The Linux build remains unverified. For macOS, install stable Rust, `ffmpeg` and `pkg-config`.

```sh
git clone --branch v1.10.0 --depth 1 https://github.com/josete734/cometa.git
cd cometa
cargo build --release
./target/release/cometa --demo
```

On Windows, see [Contributing](../../CONTRIBUTING.md) for the FFmpeg and Clang build settings.

## Data locations

On Windows, configuration lives in `%LOCALAPPDATA%\cometa-rs`, including offline maps in `maps\`. Flight files default to `Documents\cometa-rs` or the `cometa` folder on an available removable drive. Dual recordings go to `video-*` folders, and the mission journal and reports to `missions` and `reports`. While a drone position is known, Cometa writes `ultima-posicion.json` and appends to `posiciones-YYYY-MM-DD.csv` there about once per second, with the drone, pilot and take-off positions. **Settings › System › About** displays the actual paths. On macOS, the default is `~/.cometa-rs`. Use the same data folders when updating an existing installation.

**Mac with shared volumes.** In 1.10.0, automatic storage selection can pick a network share mounted under `/Volumes`. Check the destination in **F7 → System → About** before logging positions or recording video. To keep flight files on your Mac, quit Cometa and set `flights_dir_override` in `settings.json` to an absolute local path. This takes precedence over `COMETA_FLIGHTS`.
