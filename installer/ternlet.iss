#define MyAppName "Ternlet"
#ifndef MyAppVersion
  #define MyAppVersion "1.14.0"
#endif
#define MyAppPublisher "Ternlet"
#define MyAppExeName "ternlet.exe"

[Setup]
AppId={{8F9F4E2D-5C71-4B68-A9C4-2E92C7B0A114}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Ternlet-Setup-{#MyAppVersion}-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
#if Ver >= EncodeVer(6, 5, 2)
WizardImageFile=..\extensions\edge-handoff\icon.png
WizardSmallImageFile=..\extensions\edge-handoff\icon-48.png
WizardImageStretch=no
#endif
DisableProgramGroupPage=yes
SetupIconFile=..\assets\ternlet.ico
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Single self-contained Rust + GPUI executable; reuses the system Microsoft Edge WebView2 Evergreen Runtime.
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
; Bundled Manifest V3 Microsoft Edge Companion Extension for 1-click live session handoff.
Source: "..\extensions\edge-handoff\*"; DestDir: "{app}\extensions\edge-handoff"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
; Only retire the previous product's files when upgrading in place.
Type: files; Name: "{app}\mcpbrowser.exe"; Check: UpgradingLegacyBrowser
Type: files; Name: "{autoprograms}\mcpbrowser.lnk"; Check: UpgradingLegacyBrowser
Type: files; Name: "{autodesktop}\mcpbrowser.lnk"; Check: UpgradingLegacyBrowser

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F9F4E2D-5C71-4B68-A9C4-2E92C7B0A114}_is1';

function UpgradingLegacyBrowser(): Boolean;
var
  PreviousDir, PreviousName: String;
begin
  Result := RegQueryStringValue(HKCU, UninstallKey, 'DisplayName', PreviousName) and
    (Pos('mcpbrowser', Lowercase(PreviousName)) = 1) and
    RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', PreviousDir) and
    (CompareText(AddBackslash(PreviousDir), AddBackslash(ExpandConstant('{app}'))) = 0);
end;

function IsWebView2Installed(): Boolean;
var
  Ver: String;
begin
  Result :=
    (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0')) or
    (RegQueryStringValue(HKLM, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0')) or
    (RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0'));
end;

function InitializeSetup(): Boolean;
var
  ErrorCode: Integer;
begin
  Result := True;
  if not IsWebView2Installed() then
  begin
    if MsgBox(
      'Microsoft Edge WebView2 Runtime was not detected on this system.' + #13#10 +
      'Ternlet reuses the system WebView2 Runtime instead of bundling Chromium.' + #13#10#13#10 +
      'Open the official Microsoft WebView2 Evergreen download page now?',
      mbConfirmation, MB_YESNO) = IDYES then
    begin
      ShellExec('open', 'https://developer.microsoft.com/en-us/microsoft-edge/webview2/', '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
    end;
  end;
end;
