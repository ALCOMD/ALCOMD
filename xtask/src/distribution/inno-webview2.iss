function WebView2VersionPresent(Value: String): Boolean;
var
  Position, Parts: Integer;
  InNumber, Positive: Boolean;
begin
  Result := False;
  InNumber := False;
  Positive := False;
  Parts := 1;
  for Position := 1 to Length(Value) do begin
    if Value[Position] = '.' then begin
      if not InNumber or (Parts = 4) then
        Exit;
      Parts := Parts + 1;
      InNumber := False;
    end else begin
      if Pos(Value[Position], '0123456789') = 0 then
        Exit;
      InNumber := True;
      Positive := Positive or (Value[Position] <> '0');
    end;
  end;
  Result := InNumber and (Parts = 4) and Positive;
end;

function WebView2Available: Boolean;
var
  Key, Version: String;
begin
  Key := 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  Result := RegQueryStringValue(HKEY_LOCAL_MACHINE_32, Key, 'pv', Version) and
    WebView2VersionPresent(Version);
  if not Result and not IsAdminInstallMode then
    Result := RegQueryStringValue(HKEY_CURRENT_USER, Key, 'pv', Version) and
      WebView2VersionPresent(Version);
end;

function CheckWebView2: String;
var
  ErrorCode: Integer;
begin
  Result := '';
  if WebView2Available then
    Exit;
  Log('Microsoft Edge WebView2 Evergreen Runtime is unavailable for the selected installation scope.');
  Result := CustomMessage('WebView2Required');
  if WizardSilent or CommittingUpdate then
    Exit;
  if SuppressibleMsgBox(Result + #13#10#13#10 + CustomMessage('WebView2Download'),
    mbConfirmation, MB_YESNO, IDNO) <> IDYES then
    Exit;
  if not ShellExecAsOriginalUser('open', 'https://developer.microsoft.com/microsoft-edge/webview2/#download-section',
    '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode) then
    SuppressibleMsgBox(CustomMessage('SiteOpenFailed'), mbInformation, MB_OK, IDOK);
end;
