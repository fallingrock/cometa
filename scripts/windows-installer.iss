; ISCC receives the verified ZIP contents in a fresh staging directory.
[Setup]
AppId=io.github.josete734.cometa
AppName=Cometa
AppVersion={#CometaVersion}
AppPublisher=Cometa
AppPublisherURL=https://github.com/josete734/cometa
VersionInfoVersion={#FileVersion}
SetupArchitecture=x64
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Cometa
DisableDirPage=yes
DisableProgramGroupPage=yes
AppMutex=Local\cometa-rs
CloseApplications=no
RestartApplications=no
SetupIconFile=..\crates\cometa\assets\icon.ico
UninstallDisplayIcon={app}\cometa.exe
OutputBaseFilename=Cometa-Setup-x64
WizardStyle=modern dynamic
ShowLanguageDialog=no
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
english.VCAsk=Cometa requires Microsoft Visual C++ x64 14.52.37025 or later. Download and install it from Microsoft now (19 MB)?%n%nWindows may ask for administrator approval for this component. Cometa itself installs for your account only.
spanish.VCAsk=Cometa necesita Microsoft Visual C++ x64 14.52.37025 o posterior. ¿Quieres descargarlo de Microsoft e instalarlo ahora (19 MB)?%n%nWindows puede pedir permiso de administrador para este componente. Cometa se instala solo para tu usuario.
english.VCRequired=Cometa needs Microsoft Visual C++ x64. Install or repair it from https://aka.ms/vc14/vc_redist.x64.exe and run Cometa Setup again.
spanish.VCRequired=Cometa necesita Microsoft Visual C++ x64. Instálalo o repáralo desde https://aka.ms/vc14/vc_redist.x64.exe y vuelve a ejecutar el instalador de Cometa.
english.VCDownloading=Downloading and checking the Microsoft installer
spanish.VCDownloading=Descargando y verificando el instalador de Microsoft
english.VCFailed=The Microsoft installer could not be downloaded or verified.
spanish.VCFailed=No se pudo descargar o verificar el instalador de Microsoft.
english.VCCancel=The Microsoft installation was cancelled.
spanish.VCCancel=Se canceló la instalación de Microsoft.
english.VCError=Microsoft Visual C++ setup failed (code %1).
spanish.VCError=Falló la instalación de Microsoft Visual C++ (código %1).
english.VCRestart=Restart Windows to finish installing Visual C++ and run Cometa Setup again.
spanish.VCRestart=Reinicia Windows para terminar de instalar Visual C++ y vuelve a ejecutar el instalador de Cometa.

[Files]
; Only these staged files belong to the uninstaller. Never delete user folders.
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\Cometa"; Filename: "{app}\cometa.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\cometa.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Cometa}"; Flags: nowait postinstall skipifsilent

[Code]
const
  { Resolved from https://aka.ms/vc14/vc_redist.x64.exe. Update the digest
    and minimum version together when changing MSVC toolsets. }
  VCUrl = 'https://download.visualstudio.microsoft.com/download/pr/c5d455ba-0384-409f-a5c4-c8faba4b0205/7ACA0477C32519E54D888102ECF02495C8C05F83D61858A73BF75958DDC29835/VC_redist.x64.exe';
  VCSha256 = '7aca0477c32519e54d888102ecf02495c8c05f83d61858a73bf75958ddc29835';
  VCFile = 'VC_redist.x64.exe';
var
  VCPage: TDownloadWizardPage;

procedure InitializeWizard;
begin
  VCPage := CreateDownloadPage('Microsoft Visual C++ x64', CustomMessage('VCDownloading'), nil);
  VCPage.ShowBaseNameInsteadOfUrl := True;
end;

function VCFileReady(const Path: String): Boolean;
var
  Installed: Int64;
begin
  Result := GetPackedVersion(Path, Installed);
  if Result then
    Result := ComparePackedVersion(Installed, PackVersionComponents(14, 52, 37025, 0)) >= 0;
  if not Result then
    Log('Cometa VC missing or outdated: ' + Path);
end;

function VCReady(const Folder: String): Boolean;
begin
  { In x64 Setup, sys is the native System32, not SysWOW64. A registry
    entry by itself is insufficient if one of the files has gone missing. }
  Result := VCFileReady(Folder + '\vcruntime140.dll') and
            VCFileReady(Folder + '\vcruntime140_1.dll') and
            VCFileReady(Folder + '\msvcp140.dll') and
            VCFileReady(Folder + '\msvcp140_1.dll');
end;

function AllowVC: Boolean;
begin
  if WizardSilent then begin
    Result := False;
#ifdef CometaTestRuntime
    { Separate Actions-only probe. The shipped installer never accepts this flag. }
    Result := ExpandConstant('{param:TESTCONSENT|0}') = '1';
#endif
  end else
    Result := MsgBox(CustomMessage('VCAsk'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Folder, Params: String;
  ExitCode: Integer;
begin
  Result := '';
  Folder := ExpandConstant('{sys}');
#ifdef CometaTestRuntime
  { Test the missing-files path without ever changing the real Windows DLLs. }
  Folder := ExpandConstant('{tmp}\empty-fixture');
#endif
  if VCReady(Folder) then begin
    Log('Cometa VC already available');
    exit;
  end;
  Result := CustomMessage('VCRequired');
  if not AllowVC then begin
    Log('Cometa VC consent required');
    exit;
  end;

  VCPage.Clear;
  VCPage.Add(VCUrl, VCFile, VCSha256);
  VCPage.Show;
  try
    try
      VCPage.Download;
    except
      Log(GetExceptionMessage);
      if VCPage.AbortedByUser then
        Result := CustomMessage('VCCancel') + #13#10 + Result
      else
        Result := CustomMessage('VCFailed') + #13#10 + Result;
      exit;
    end;
  finally
    VCPage.Hide;
  end;
  Log('Cometa VC verified download');

  { Another installer may have finished while we downloaded the package.
    Never attempt to downgrade a newer runtime or elevate Cometa itself. }
  if not VCReady(ExpandConstant('{sys}')) then begin
    Params := '/install /passive /norestart';
#ifdef CometaTestRuntime
    Params := '/install /quiet /norestart';
#endif
    { Microsoft's bootstrapper requests UAC when needed. Exec waits for its
      actual exit code. A cancelled UAC prompt can also be an HRESULT. }
    if not Exec(ExpandConstant('{tmp}\') + VCFile, Params, '', SW_SHOWNORMAL,
                ewWaitUntilTerminated, ExitCode) then begin
      if ExitCode = 1223 then
        Result := CustomMessage('VCCancel') + #13#10 + Result
      else
        Result := SysErrorMessage(ExitCode) + #13#10 + Result;
      exit;
    end;
    Log('Cometa VC result ' + IntToStr(ExitCode));
    case (ExitCode and $FFFF) of
      3010, 1641: begin
        NeedsRestart := True;
        Result := CustomMessage('VCRestart');
        exit;
      end;
      1223, 1602: begin
        Result := CustomMessage('VCCancel') + #13#10 + Result;
        exit;
      end;
    end;
    if ExitCode <> 0 then begin
      Result := FmtMessage(CustomMessage('VCError'), [IntToStr(ExitCode)]) + #13#10 + Result;
      exit;
    end;
  end;
  if not VCReady(ExpandConstant('{sys}')) then
    exit;
  Result := '';
#ifdef CometaTestRuntime
  { Stop before writing any Cometa files. The real setup is tested separately. }
  Log('Cometa VC probe passed');
  Result := 'Cometa VC probe complete';
#endif
end;
