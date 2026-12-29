; The Windows installer, as Inno Setup reads it: `bin/windows-installer.ps1`
; compiles it, and says with /D what it was given — the Version, the Binary,
; the directory of Licenses, and the Output directory.
;
; It installs for the one user, who then needs no administrator to, unless
; it is run with /ALLUSERS. `HKA`, `{autopf}` and `{autoprograms}` are the
; user's or the machine's to match.

#define Name "gamut"
#define Program "gamut.exe"
#define Homepage "https://github.com/dcervelli/gamut"
#define ProgId "com.dcervelli.gamut.image"
#define Capabilities "Software\gamut\Capabilities"

; Every extension the decoders read, which a test in `cli.rs` holds it to.
#define Extensions "jpg jpeg jpe jfif png gif webp jxl tif tiff bmp ico heic heif hif avif exr hdr pnm pbm pgm ppm pam dng nef nrw cr2 cr3 crw arw srf sr2 raf orf rw2 rwl pef srw 3fr fff iiq mef mos erf dcr kdc mrw"

[Setup]
; What Windows knows the installed program by, so that a later version goes
; in over an earlier one. Never to change.
AppId=com.dcervelli.gamut
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Dan Cervelli
AppPublisherURL={#Homepage}
AppSupportURL={#Homepage}/issues
AppUpdatesURL={#Homepage}/releases
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#Program}
SetupIconFile=windows-icon.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename={#Name}-{#Version}-x64-setup
; Explorer is told of the file types, and every new terminal of the path.
ChangesAssociations=yes
ChangesEnvironment=yes

[Tasks]
Name: path; Description: "Add gamut to the PATH, to run it from a terminal"

[Files]
Source: "{#Binary}\{#Program}"; DestDir: "{app}"; Flags: ignoreversion
; Beside the program, which is where it looks: see render/adapter/windows.rs.
Source: "{#Binary}\dxcompiler.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Licenses}\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Program}"

; The program is offered for the files it reads, in "Open with" and in
; Settings under "Default apps", and made the default for none of them: that
; is the user's to choose, and Windows lets no installer.
[Registry]
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueData: "Image"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Program},0"
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Program}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#Name}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Program}"" ""%1"""
Root: HKA; Subkey: "Software\gamut"; Flags: uninsdeletekey
Root: HKA; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#Name}"
Root: HKA; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Image viewer"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#Name}"; ValueData: "{#Capabilities}"; Flags: uninsdeletevalue

#define Rest Extensions + " "
#sub OfferFor
  #define Extension Copy(Rest, 1, Pos(" ", Rest) - 1)
  #expr Rest = Copy(Rest, Pos(" ", Rest) + 1)
Root: HKA; Subkey: "Software\Classes\.{#Extension}"; Flags: uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\.{#Extension}\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}\SupportedTypes"; ValueType: string; ValueName: ".{#Extension}"; ValueData: ""
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".{#Extension}"; ValueData: "{#ProgId}"
#endsub
#for {0; Len(Rest) > 0; 0} OfferFor

[Run]
Filename: "{app}\{#Program}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent

[Code]
{ The PATH is one string that every program on the machine shares, so it is
  read as it is kept, with its variables unexpanded, and one that is there
  and cannot be read is left alone rather than written over. }

function EnvironmentRoot: Integer;
begin
  if IsAdminInstallMode then Result := HKLM else Result := HKCU;
end;

function EnvironmentKey: String;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

function ReadPath(var Path: String): Boolean;
begin
  Path := '';
  Result := RegQueryStringValue(EnvironmentRoot, EnvironmentKey, 'Path', Path)
    or not RegValueExists(EnvironmentRoot, EnvironmentKey, 'Path');
end;

{ Where in Path Directory is, whatever case it is written in, or 0. }
function Find(Directory, Path: String): Integer;
begin
  Result := Pos(';' + AnsiLowercase(Directory) + ';', ';' + AnsiLowercase(Path) + ';');
end;

procedure AddToPath(Directory: String);
var
  Path: String;
begin
  if not ReadPath(Path) or (Find(Directory, Path) > 0) then Exit;
  if (Path <> '') and (Path[Length(Path)] <> ';') then Path := Path + ';';
  RegWriteExpandStringValue(EnvironmentRoot, EnvironmentKey, 'Path', Path + Directory);
end;

procedure RemoveFromPath(Directory: String);
var
  Path: String;
  At: Integer;
begin
  if not ReadPath(Path) then Exit;
  At := Find(Directory, Path);
  if At = 0 then Exit;
  { With the separator after it, or as the last one the one before it. }
  if (At > 1) and (At + Length(Directory) > Length(Path)) then At := At - 1;
  Delete(Path, At, Length(Directory) + 1);
  RegWriteExpandStringValue(EnvironmentRoot, EnvironmentKey, 'Path', Path);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('path') then
    AddToPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
