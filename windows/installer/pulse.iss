; Builds Pulse-Windows-<version>-Setup.exe: one Setup program for ARM64 and x64 PCs, installed for the current
; user. Needs Inno Setup 6.3 or later, with rustc (for the Rust standard library's licence page) and Windows
; PowerShell (powershell.exe, for the icon) on PATH. From this folder, on one line:
;
;   ISCC.exe "/DArm64Dir=..\target\aarch64-pc-windows-msvc\release" "/DX64Dir=..\target\x86_64-pc-windows-msvc\release" "/DOutDir=<folder for the Setup program>" pulse.iss
;
; Arm64Dir and X64Dir each hold one release build of pulse-app.exe and pulse.exe.

#if !Defined(Arm64Dir) || !Defined(X64Dir) || !Defined(OutDir)
  #error Pass /DArm64Dir, /DX64Dir and /DOutDir: see the top of this file
#endif
#define AppVersion ReadIni(SourcePath + "..\Cargo.toml", "workspace.package", "version")
#if AppVersion == ""
  #error No version under [workspace.package] in ..\Cargo.toml
#endif
#define RustDoc ExecAndGetFirstLine("rustc.exe", "--print sysroot") + "\share\doc\rust\COPYRIGHT-library.html"
; The programs carry no icon of their own, so the shortcut and Setup get one made from the app's PNG.
#define Icon GetEnv("TEMP") + "\pulse-setup.ico"
#if Exec("powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File """ + SourcePath + "icon.ps1"" """ + SourcePath + "..\app\assets\pulse-icon.png"" """ + Icon + """") != 0
  #error icon.ps1 could not make the icon
#endif

[Setup]
AppId={{2625B95B-C1EC-4E98-9557-A9D1F7A38BB6}
AppName=Pulse
AppVersion={#AppVersion}
UninstallDisplayName=Pulse
UninstallDisplayIcon={app}\pulse.ico
SetupIconFile={#Icon}
WizardStyle=modern
; For the current user, with no administrator prompt: {autopf} is then %LOCALAPPDATA%\Programs.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Pulse
DisableDirPage=yes
DisableProgramGroupPage=yes
; Setup itself is a 32-bit x86 program (the only kind Inno Setup 6 makes, and Inno Setup 7's default), so this
; one file also starts on ARM64 Windows 10, which can't run x64 programs. 32-bit Windows is refused.
ArchitecturesAllowed=x64compatible or arm64
ArchitecturesInstallIn64BitMode=x64compatible or arm64
MinVersion=10.0
; Pulse has no named mutex for AppMutex, and Uninstall has no Restart Manager: [Code] below ends a running copy.
CloseApplications=no
OutputDir={#OutDir}
OutputBaseFilename=Pulse-Windows-{#AppVersion}-Setup
Compression=lzma2
SolidCompression=yes

[Files]
; The ARM64 programs on ARM64 Windows, the x64 programs everywhere else.
Source: "{#Arm64Dir}\pulse-app.exe"; DestDir: "{app}"; Check: IsArm64; Flags: ignoreversion
Source: "{#Arm64Dir}\pulse.exe"; DestDir: "{app}"; Check: IsArm64; Flags: ignoreversion
Source: "{#X64Dir}\pulse-app.exe"; DestDir: "{app}"; Check: not IsArm64; Flags: ignoreversion
Source: "{#X64Dir}\pulse.exe"; DestDir: "{app}"; Check: not IsArm64; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RustDoc}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Icon}"; DestDir: "{app}"; DestName: "pulse.ico"; Flags: ignoreversion
; This release's holiday film and its still, when ..\films holds one. Pulse plays the films it finds and no others.
Source: "..\films\holiday-*"; DestDir: "{app}\films"; Flags: ignoreversion skipifsourcedoesntexist

[InstallDelete]
; An earlier release's film.
Type: files; Name: "{app}\films\holiday-*"

[Icons]
Name: "{autoprograms}\Pulse"; Filename: "{app}\pulse-app.exe"; IconFilename: "{app}\pulse.ico"

[Run]
Filename: "{app}\pulse-app.exe"; Description: "{cm:LaunchProgram,Pulse}"; Flags: nowait postinstall skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

var
  Relaunch: String;

// Closes the Pulse that runs from this folder, so its files can be replaced or removed: asks first, which lets
// Pulse finish writing a renewed Grok sign-in, and ends it when it is still there after 10 seconds (0.1.1 and
// older don't close when asked). Pulse marks itself running with a file lock in its data folder, which Setup
// leaves alone.
procedure StopPulse;
var
  Path: String;
  ResultCode: Integer;
begin
  Path := ExpandConstant('{app}\pulse-app.exe');
  StringChangeEx(Path, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -Command "Get-Process pulse-app -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq ''' + Path +
    ''' } | ForEach-Object { & $env:SystemRoot\System32\taskkill.exe /PID $_.Id | Out-Null; ' +
    'if (-not $_.WaitForExit(10000)) { $_.Kill(); [void]$_.WaitForExit(10000) } }"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopPulse;
  // Pulse's updater passes /RELAUNCH=1.
  if ExpandConstant('{param:RELAUNCH|0}') = '1' then
    Relaunch := ExpandConstant('{app}\pulse-app.exe');
  Result := '';
end;

// Setup closed Pulse to update it: it comes back also when the update failed or was cancelled after that.
procedure DeinitializeSetup;
var
  ResultCode: Integer;
begin
  if (Relaunch <> '') and FileExists(Relaunch) then
    Exec(Relaunch, '', '', SW_SHOWNORMAL, ewNoWait, ResultCode);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    StopPulse;
    // Pulse's own "start with Windows" value, only when it starts the copy being removed.
    if RegQueryStringValue(HKCU, RunKey, 'Pulse', Command) and
       (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(RemoveQuotes(Command))) = 1) then
      RegDeleteValue(HKCU, RunKey, 'Pulse');
  end;
end;
