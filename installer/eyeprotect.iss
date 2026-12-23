; Builds eyeprotect-setup.exe with Inno Setup 6. Run scripts\package-windows.ps1 instead of
; compiling this by hand, so that the program inside is up to date.
;
; Installs for the current user only, so it never asks for an administrator. The app updates
; itself by running this with /SILENT /UPDATE.

#define Exe "..\target\release\eyeprotect.exe"
#define Page "https://github.com/leongyeehang/eyeprotect"
#define Major
#define Minor
#define Patch
#define Build
#expr GetVersionComponents(Exe, Major, Minor, Patch, Build)
#define Version Str(Major) + "." + Str(Minor) + "." + Str(Patch)

[Setup]
; Never change this, or updates would install a second copy.
AppId={{7D2B8E54-3C1F-4B0A-9E6D-52F0A1C7E9B3}
AppName=eyeprotect
AppVersion={#Version}
AppVerName=eyeprotect {#Version}
AppPublisher=The eyeprotect contributors
AppPublisherURL={#Page}
AppSupportURL={#Page}/issues
AppUpdatesURL={#Page}/releases/latest
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DefaultDirName={autopf}\eyeprotect
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
UsePreviousTasks=no
CloseApplications=no
WizardStyle=modern
WizardImageFile=side.png
WizardSmallImageFile=..\docs\logo.png
SetupIconFile=..\crates\app\assets\eyeprotect.ico
UninstallDisplayIcon={app}\eyeprotect.exe
UninstallDisplayName=eyeprotect
OutputDir=..\dist
OutputBaseFilename=eyeprotect-setup
Compression=lzma2/max
SolidCompression=yes

[Messages]
WizardSelectTasks=Set up eyeprotect
SelectTasksDesc=You can change these later in its settings.
SelectTasksLabel2=eyeprotect should:
FinishedHeadingLabel=eyeprotect is installed
FinishedLabelNoIcons=Look for the green eye near the clock. Windows may hide it behind the ^ arrow.
FinishedLabel=Look for the green eye near the clock. Windows may hide it behind the ^ arrow.
ClickFinish=%n

[Tasks]
Name: startup; Description: "Start when I sign in"
Name: updates; Description: "Check for updates once a day"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\app\assets\AtkinsonHyperlegibleNext-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\eyeprotect"; Filename: "{app}\eyeprotect.exe"; Comment: "A tiny break reminder for your eyes"

[Run]
; An update keeps whatever the user has chosen since.
Filename: "{app}\eyeprotect.exe"; Parameters: "--setup {code:Choices}"; Check: not IsUpdate
Filename: "{app}\eyeprotect.exe"; Parameters: "--updated"; Flags: nowait; Check: IsUpdate
Filename: "{app}\eyeprotect.exe"; Description: "Start eyeprotect now"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE = $0010;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

var
  TasksShown, Installed: Boolean;

function IsUpdate: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/UPDATE') = 0 then
      Result := True;
end;

function OnOff(On: Boolean): String;
begin
  if On then Result := 'on' else Result := 'off';
end;

function Choices(Param: String): String;
begin
  Result := 'login=' + OnOff(WizardIsTaskSelected('startup')) +
    ' updates=' + OnOff(WizardIsTaskSelected('updates'));
end;

function SettingsFile: String;
begin
  Result := ExpandConstant('{userappdata}\eyeprotect\settings.toml');
end;

function UpdatesTurnedOff: Boolean;
var
  Lines: TArrayOfString;
  I: Integer;
  Line: String;
begin
  Result := False;
  if LoadStringsFromFile(SettingsFile, Lines) then
    for I := 0 to GetArrayLength(Lines) - 1 do begin
      Line := Lines[I];
      StringChangeEx(Line, ' ', '', True);
      if Pos('check_for_updates=false', Line) = 1 then
        Result := True;
    end;
end;

{ Inno Setup cuts off the ticks on screens with large scaling, and puts the logo in the corner. }
procedure InitializeWizard;
var
  Logo: TBitmapImage;
begin
  WizardForm.TasksList.Offset := ScaleX(9);
  WizardForm.RunList.Offset := ScaleX(9);
  Logo := WizardForm.WizardSmallBitmapImage;
  Logo.SetBounds(WizardForm.MainPanel.Width - ScaleX(54), ScaleY(8), ScaleX(42), ScaleY(42));
end;

{ Installing over an existing copy starts from what the user has now. }
procedure CurPageChanged(Page: Integer);
var
  Command: String;
begin
  if Page = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
  if (Page = wpSelectTasks) and not TasksShown then begin
    TasksShown := True;
    if UpdatesTurnedOff then
      WizardSelectTasks('!updates');
    if FileExists(ExpandConstant('{app}\eyeprotect.exe')) and not RegQueryStringValue(HKCU, RunKey, 'eyeprotect', Command) then
      WizardSelectTasks('!startup');
  end;
end;

function CanReplace(Exe: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := not FileExists(Exe);
  if not Result then
    try
      Stream := TFileStream.Create(Exe, fmOpenReadWrite or fmShareExclusive);
      Stream.Free;
      Result := True;
    except
    end;
end;

{ Asks the app and its settings window to close, and waits until the program file is free. }
function CloseApp: Boolean;
var
  Attempt: Integer;
  Window: HWND;
begin
  Result := False;
  for Attempt := 1 to 50 do begin
    Window := FindWindowByClassName('eyeprotect-settings');
    if Window <> 0 then
      PostMessage(Window, WM_CLOSE, 0, 0);
    Window := FindWindowByClassName('eyeprotect');
    if Window <> 0 then
      PostMessage(Window, WM_CLOSE, 0, 0)
    else if CanReplace(ExpandConstant('{app}\eyeprotect.exe')) then begin
      Result := True;
      exit;
    end;
    Sleep(200);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not CloseApp then
    Result := 'eyeprotect is still running. Choose Quit in its tray menu, then try again.';
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    Installed := True;
end;

{ If an update fails, bring back the version that was running. }
procedure DeinitializeSetup;
var
  Code: Integer;
  Exe: String;
begin
  if IsUpdate and not Installed then begin
    try
      Exe := ExpandConstant('{app}\eyeprotect.exe');
      if FileExists(Exe) then
        Exec(Exe, '', '', SW_SHOWNORMAL, ewNoWait, Code);
    except
    end;
    MsgBox('eyeprotect could not be updated. You still have the version you had before.', mbInformation, MB_OK);
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseApp;
  if not Result then
    SuppressibleMsgBox('eyeprotect is still running. Choose Quit in its tray menu, then try again.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command, Folder: String;
begin
  if Step = usUninstall then
    { Another copy may be the one that starts at sign-in. }
    if RegQueryStringValue(HKCU, RunKey, 'eyeprotect', Command) then
      if CompareText(Command, '"' + ExpandConstant('{app}\eyeprotect.exe') + '"') = 0 then
        RegDeleteValue(HKCU, RunKey, 'eyeprotect');
  if Step = usPostUninstall then begin
    Folder := ExpandConstant('{userappdata}\eyeprotect');
    if DirExists(Folder) then
      if SuppressibleMsgBox('Do you also want to delete your eyeprotect settings?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then begin
        DeleteFile(Folder + '\settings.toml');
        DeleteFile(Folder + '\eyeprotect.log');
        RemoveDir(Folder);
      end;
  end;
end;
