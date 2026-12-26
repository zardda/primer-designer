; Inno Setup 6 Installer Script for Primer Designer v2.0 (Rust Desktop App)
#define MyAppName "敲除引物设计工具"
#define MyAppVersion "2.0.0"
#define MyAppVerName "敲除引物设计工具 v2.0"
#define MyAppPublisher "Primer Designer"
#define MyAppExeName "primer-designer-gui.exe"

[Setup]
AppId={{B4E7C291-6F38-4D2A-9A51-8E3C0F4D2B19}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppVerName}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\PrimerDesigner
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir=..\dist
OutputBaseFilename=PrimerDesigner-2.0.0-Windows-x64-Setup
DisableProgramGroupPage=yes
CloseApplications=yes

[Languages]
Name: "zhcn"; MessagesFile: "compiler:Default.isl"

[Messages]
SetupWindowTitle=安装 — %1
ButtonBack=< 上一步(&B)
ButtonNext=下一步(&N) >
ButtonInstall=安装(&I)
ButtonCancel=取消
ButtonFinish=完成(&F)
ButtonBrowse=浏览(&R)...
ButtonOK=确定
WelcomeLabel1=欢迎使用 [name] 安装向导
WelcomeLabel2=此向导将在您的计算机上安装 [name/ver]（Rust 独立桌面版，内置 libprimer3 与禾谷镰孢 PH-1 参考基因组，支持自定义添加任意物种基因组与注释文件）。%n%n建议您在继续之前关闭其他所有应用程序。
SelectDirLabel3=安装程序将把 [name] 安装到下列文件夹中。
SelectDirBrowseLabel=单击“下一步”继续。如果您想选择其他文件夹，请单击“浏览”。
SelectTasksLabel2=请选择在安装 [name] 期间需要执行的附加任务，然后单击“下一步”。
ReadyLabel1=安装程序现在准备开始在您的计算机上安装 [name]。
ReadyLabel2a=单击“安装”继续此安装过程；如果您想检查或更改任何设置，请单击“上一步”。
InstallingLabel=正在安装 [name]，请稍候...
FinishedHeadingLabel=[name] 安装向导已完成
FinishedLabel=安装程序已在您的计算机上安装了 [name]。可以通过选择已安装的快捷方式运行此应用程序。
FinishedLabelNoIcons=安装程序已在您的计算机上安装了 [name]。
ClickFinish=单击“完成”退出安装向导。
ExitSetupTitle=退出安装程序
ExitSetupMessage=安装尚未完成。如果您现在退出，程序将不会被安装。%n%n确定要退出安装程序吗？
WizardSelectDir=选择目标位置
WizardSelectTasks=选择附加任务
WizardReady=准备安装
WizardInstalling=正在安装
WizardFinished=安装完成

[CustomMessages]
zhcn.CreateDesktopIcon=创建桌面快捷方式(&D)
zhcn.AddToPath=将命令行工具 primer-designer 添加到用户 PATH(&P)
zhcn.LaunchApp=立即启动 {#MyAppName}
zhcn.AdditionalIcons=快捷方式：
zhcn.CliOptions=命令行选项：
zhcn.UsageDoc=使用说明
zhcn.UninstallApp=卸载 {#MyAppName}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addtopath"; Description: "{cm:AddToPath}"; GroupDescription: "{cm:CliOptions}"; Flags: unchecked

[Files]
Source: "..\primer-designer-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\primer-designer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\config.json.example"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\使用说明.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\data\genome.fa.gz"; DestDir: "{app}\data"; Flags: ignoreversion
Source: "..\data\ann.gff3.gz"; DestDir: "{app}\data"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\{#MyAppName}\{cm:UsageDoc}"; Filename: "{app}\使用说明.txt"; WorkingDir: "{app}"
Name: "{autoprograms}\{#MyAppName}\{cm:UninstallApp}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchApp}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\网址.txt"
Type: files; Name: "{app}\data\genomes.json"
Type: filesandordirs; Name: "{app}\data\custom"

[Code]
const
  EnvKey = 'Environment';

function NeedsAddPath(Param: string): Boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;

procedure AddToUserPath(Dir: string);
var
  OrigPath: string;
begin
  if not NeedsAddPath(Dir) then
    exit;
  if RegQueryStringValue(HKCU, EnvKey, 'Path', OrigPath) then
  begin
    if (OrigPath <> '') and (OrigPath[Length(OrigPath)] <> ';') then
      OrigPath := OrigPath + ';';
    OrigPath := OrigPath + Dir;
  end
  else
    OrigPath := Dir;
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', OrigPath);
end;

procedure RemoveFromUserPath(Dir: string);
var
  OrigPath, UpperPath, UpperDir: string;
  P, Len: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', OrigPath) then
    exit;
  UpperPath := ';' + Uppercase(OrigPath) + ';';
  UpperDir := ';' + Uppercase(Dir) + ';';
  P := Pos(UpperDir, UpperPath);
  if P > 0 then
  begin
    Len := Length(Dir);
    if (P > 1) and (P + Len < Length(UpperPath)) then
      Delete(OrigPath, P, Len + 1)
    else if (P = 1) and (Length(OrigPath) > Len) and (OrigPath[Len + 1] = ';') then
      Delete(OrigPath, 1, Len + 1)
    else if (P > 1) and (OrigPath[P - 1] = ';') then
      Delete(OrigPath, P - 1, Len + 1)
    else
      Delete(OrigPath, P, Len);
    RegWriteExpandStringValue(HKCU, EnvKey, 'Path', OrigPath);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToUserPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromUserPath(ExpandConstant('{app}'));
end;
