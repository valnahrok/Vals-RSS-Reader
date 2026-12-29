; Native Inno Setup 6 Installer Script for Val's RSS Reader
; Builds dist\vRSS-Setup.exe from dist\vRSS.exe (requests UAC admin rights for Program Files)

#define MyAppName "Val's RSS Reader"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "Valnahrok"
#define MyAppExeName "vRSS.exe"
#define MyAppId "{{8E9A3B4C-2F1D-4A7E-9C6B-5D4E3F2A1B0C}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\vRSS Reader
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=vRSS-Setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
VersionInfoVersion={#MyAppVersion}.0
VersionInfoProductName={#MyAppName} Setup
VersionInfoDescription={#MyAppName} Installer
VersionInfoCompany={#MyAppPublisher}
VersionInfoCopyright={#MyAppPublisher}

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
german.CreateStartMenuIcon=Startmenü-Eintrag erstellen
english.CreateStartMenuIcon=Create a Start Menu shortcut
german.EnableAutostart=Mit Windows starten (Autostart)
english.EnableAutostart=Start automatically with Windows
german.AdditionalOptions=Weitere Optionen:
english.AdditionalOptions=Additional options:
german.UninstallUserDataPrompt=Möchtest du auch alle Benutzerdaten (Feeds, Artikel, Bilder-Cache und Einstellungen in AppData) unwiderruflich löschen?%n%nWähle „Nein“, um deine Feeds und Einstellungen für eine spätere Neuinstallation zu behalten.
english.UninstallUserDataPrompt=Do you also want to permanently delete all user data (feeds, articles, image cache, and settings in AppData)?%n%nChoose "No" to keep your feeds and settings for a future reinstallation.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "startmenuicon"; Description: "{cm:CreateStartMenuIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "{cm:EnableAutostart}"; GroupDescription: "{cm:AdditionalOptions}"; Flags: unchecked

[Files]
Source: "..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: startmenuicon

[Registry]
; Register AppUserModelID for native Windows 10/11 Toast Notifications (removed cleanly on uninstall)
Root: HKA; Subkey: "Software\Classes\AppUserModelId\valnahrok.valsrssreader.gpui.1.0"; ValueType: string; ValueName: "DisplayName"; ValueData: "{#MyAppName}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
procedure StopRunningApp();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#MyAppExeName} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningApp();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningApp();
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { Manage per-user HKCU Autostart so the non-admin app can also toggle it cleanly in Settings }
  if CurStep = ssPostInstall then
  begin
    RegDeleteValue(HKEY_LOCAL_MACHINE, 'Software\Microsoft\Windows\CurrentVersion\Run', 'ValsRSSReader');
    if WizardIsTaskSelected('autostart') then
    begin
      RegWriteStringValue(
        HKEY_CURRENT_USER,
        'Software\Microsoft\Windows\CurrentVersion\Run',
        'ValsRSSReader',
        '"' + ExpandConstant('{app}\{#MyAppExeName}') + '"'
      );
    end
    else
    begin
      RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'ValsRSSReader');
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { Always remove Autostart entry on uninstall (even if enabled later inside Settings) }
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'ValsRSSReader');
    RegDeleteValue(HKEY_LOCAL_MACHINE, 'Software\Microsoft\Windows\CurrentVersion\Run', 'ValsRSSReader');

    if not UninstallSilent then
    begin
      DataDir := ExpandConstant('{userappdata}\ValsRSSReader');
      if DirExists(DataDir) then
      begin
        if MsgBox(CustomMessage('UninstallUserDataPrompt'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        begin
          DelTree(DataDir, True, True, True);
        end;
      end;
    end;
  end;
end;
