; The Windows installer, which script/bundle-windows compiles with Inno Setup 6. It installs for the current user, without
; administrator rights, and also carries out the updates of crates/lazybird/src/updates.rs, which starts it with:
;
;   /DIR=<folder>   the installation to update
;   /UPDATE=<pid>   the browser to wait for, in place of asking the user to close it
;   /RELAUNCH=1     opens the browser when it is done, also after a failure
;
; The browser is in {app}\app. A new version is unpacked beside it, in {app}\new, and takes its place by a rename. So an
; update that fails leaves the old version as it was, and no file of an old version stays behind in a new one.

#define ProgId "LazybirdHTML"
#define Client "Software\Clients\StartMenuInternet\Lazybird"
#define Executable "{app}\app\bin\lazybird.exe"

[Setup]
AppId=com.lazybirdbrowser.Lazybird
AppName=Lazybird
AppVersion={#Version}
AppVerName=Lazybird {#Version}
AppPublisher=Lazybird
AppPublisherURL=https://github.com/lazybird-browser/lazybird
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Lazybird
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
SetupMutex=com.lazybirdbrowser.Lazybird.Setup
; The code below looks for a running browser. Inno Setup would look for programs that use the files it writes, which are
; in {app}\new, where nothing runs.
CloseApplications=no
ChangesAssociations=yes
SetupIconFile={#Icon}
UninstallDisplayIcon={#Executable}
UninstallDisplayName=Lazybird
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#OutputDirectory}
OutputBaseFilename={#OutputName}

[Files]
Source: "{#Bundle}\*"; DestDir: "{app}\new"; Flags: recursesubdirs createallsubdirs ignoreversion uninsneveruninstall
; This one comes last, when all of the new version is there.
Source: "{#Bundle}\LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion; AfterInstall: PutNewVersionInPlace

[Icons]
Name: "{userprograms}\Lazybird"; Filename: "{#Executable}"; Comment: "A web browser with the Ladybird engine"

; The same keys that Ladybird's DefaultBrowserWindows.cpp writes, with the names that bridge/bridge.cmake gives it. Written
; here too, so that Windows lists Lazybird as a browser from the start, and the uninstaller takes them out again.
[Registry]
Root: HKCU; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueData: "Lazybird HTML Document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueData: "{#Executable},0"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueData: """{#Executable}"" -- ""%1"""
Root: HKCU; Subkey: "Software\Classes\.htm\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.html\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.xht\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.xhtml\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#Client}"; ValueType: string; ValueData: "Lazybird"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Client}\DefaultIcon"; ValueType: string; ValueData: "{#Executable},0"
Root: HKCU; Subkey: "{#Client}\shell\open\command"; ValueType: string; ValueData: """{#Executable}"""
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Lazybird"
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A web browser with the Ladybird engine"
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{#Executable},0"
Root: HKCU; Subkey: "{#Client}\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xht"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xhtml"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "Lazybird"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Lazybird"; ValueData: "{#Client}\Capabilities"; Flags: uninsdeletevalue
; bridge/NotificationsWindows.cpp writes this one, when a page first shows a notification.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\com.lazybirdbrowser.Lazybird"; ValueType: none; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{#Executable}"; Description: "Open Lazybird"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\app"
Type: filesandordirs; Name: "{app}\new"
Type: filesandordirs; Name: "{app}\old"
Type: dirifempty; Name: "{app}"
Type: filesandordirs; Name: "{localappdata}\Lazybird\Updates"
Type: dirifempty; Name: "{localappdata}\Lazybird"

[Code]
const
  // main.rs holds this while the browser runs.
  MutexOfBrowser = 'com.lazybirdbrowser.Lazybird.Running';
  SynchronizeAccess = $00100000;
  WaitTimeout = $00000102;
  BrowserExitTimeout = 120000;
  RenameAttempts = 60;
  RenameRetryDelay = 500;

var
  FolderOfNewVersion: String;
  ReplacementFailed: Boolean;

function OpenProcess(Access: LongWord; InheritHandle: LongInt; ProcessId: LongWord): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: LongWord): LongWord;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): LongInt;
  external 'CloseHandle@kernel32.dll stdcall';

function ProcessToUpdate: Integer;
begin
  Result := StrToIntDef(ExpandConstant('{param:UPDATE|0}'), 0);
end;

function BrowserEnded(ProcessId: Integer): Boolean;
var
  Browser: THandle;
begin
  Browser := OpenProcess(SynchronizeAccess, 0, ProcessId);
  // A process that has ended can't be opened.
  Result := Browser = 0;
  if not Result then
  begin
    Result := WaitForSingleObject(Browser, BrowserExitTimeout) <> WaitTimeout;
    CloseHandle(Browser);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if ProcessToUpdate <> 0 then
  begin
    if not BrowserEnded(ProcessToUpdate) then
      Result := 'Lazybird did not close.';
  end
  else
    while (Result = '') and CheckForMutexes(MutexOfBrowser) do
      if SuppressibleMsgBox('Lazybird is running. Close it, then choose Retry.', mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
        Result := 'Lazybird is running.';

  if Result = '' then
  begin
    FolderOfNewVersion := ExpandConstant('{app}\new');
    DelTree(FolderOfNewVersion, True, True, True);
  end;
end;

procedure PutNewVersionInPlace;
var
  Current, Old: String;
  Attempt: Integer;
begin
  Current := ExpandConstant('{app}\app');
  Old := ExpandConstant('{app}\old');
  // An installer that was stopped between its two renames left the only version here.
  if not DirExists(Current) and DirExists(Old) then
    RenameFile(Old, Current);

  // The last helper processes may still be ending, and a virus scanner may be reading the new files. Windows renames no
  // folder with open files.
  for Attempt := 1 to RenameAttempts do
  begin
    DelTree(Old, True, True, True);
    if not DirExists(Current) or RenameFile(Current, Old) then
    begin
      if RenameFile(FolderOfNewVersion, Current) then
      begin
        DelTree(Old, True, True, True);
        Exit;
      end;
      if DirExists(Old) then
        RenameFile(Old, Current);
    end;
    Sleep(RenameRetryDelay);
  end;

  ReplacementFailed := True;
  Log('Unable to put the new version in place.');
  SuppressibleMsgBox('Unable to replace the files of Lazybird, because another program is using them.', mbCriticalError, MB_OK, IDOK);
end;

function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if ReplacementFailed then
    Result := 1;
end;

// This also runs when the installation failed or was cancelled.
procedure DeinitializeSetup;
var
  Executable: String;
  ErrorCode: Integer;
begin
  if FolderOfNewVersion <> '' then
    DelTree(FolderOfNewVersion, True, True, True);

  if ExpandConstant('{param:RELAUNCH|0}') = '1' then
  begin
    Executable := AddBackslash(ExpandConstant('{param:DIR}')) + 'app\bin\lazybird.exe';
    if not Exec(Executable, '', GetEnv('USERPROFILE'), SW_SHOWNORMAL, ewNoWait, ErrorCode) then
      Log('Unable to open Lazybird: ' + SysErrorMessage(ErrorCode));
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := True;
  while Result and CheckForMutexes(MutexOfBrowser) do
    Result := SuppressibleMsgBox('Lazybird is running. Close it, then choose Retry.', mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Profile: String;
begin
  Profile := ExpandConstant('{localappdata}\Lazybird\Profile');
  if (CurUninstallStep = usUninstall) and DirExists(Profile) then
    if SuppressibleMsgBox('Do you also want to delete your Lazybird profile? It has your bookmarks, history, cookies, extensions and settings.' + #13#10#13#10 +
      'This can''t be undone.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Profile, True, True, True);
end;
