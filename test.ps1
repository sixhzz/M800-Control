# Teste de ponta a ponta com o mouse real. Usa uma copia separada do programa e devolve a configuracao original no fim.
# Antes: cargo build --release --features teste --target-dir target\teste   (e feche o M800 Control)
param([string]$Bin = "$PSScriptRoot\target\teste\release")
$probe = "$Bin\probe.exe"; $dir = "$Bin\ponta-a-ponta"; $script:fail = 0
New-Item -ItemType Directory -Force "$dir\dados" | Out-Null; Copy-Item "$Bin\m800-control.exe" "$dir\M800 Teste.exe" -Force
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class T {
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int k);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  public static void Key(byte k, bool up) { keybd_event(k, 0, up ? 2u : 0u, IntPtr.Zero); }
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int p);
  public static int Fg() { int p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
}
'@
function Test-That($name, $ok) { if ($ok) { "OK    $name" } else { $script:fail++; "FALHA $name" } }
function Get-Mouse { for ($i = 0; $i -lt 4; $i++) { $o = [string]@(& $probe --hex)[-1]; if ($o -match '^[0-9A-F]{192}$') { return $o } }; return '' }
function Get-Keys { for ($i = 0; $i -lt 4; $i++) { $o = [string]@(& $probe --getkeys)[-1]; if ($o -match '^[0-9A-F]{72}$') { return $o } }; return '' }
function Wait-Mouse([scriptblock]$cond, $sec = 14) { $t = (Get-Date).AddSeconds($sec); do { $h = Get-Mouse; if ($h -and (& $cond $h)) { return $true } } while ((Get-Date) -lt $t); return $false }
function Get-Byte($h, $i) { [Convert]::ToInt32($h.Substring($i * 2, 2), 16) }

$orig = Get-Mouse; if (-not $orig) { 'mouse sem resposta'; exit 9 }
$origKeys = Get-Keys; if (-not $origKeys) { 'botoes sem resposta'; exit 9 }
[IO.File]::WriteAllText("$dir\original-antes-do-teste.txt", "$orig`r`n$origKeys")
$A = [Windows.Automation.AutomationElement]; $app = $null
try {
    # --- B: perfil automatico + troca de funcao de botao, iniciando na bandeja
    New-Item -ItemType Directory -Force "$dir\dados" | Out-Null; Get-ChildItem "$dir\dados" | Remove-Item
    $fg = (Get-Process -Id ([T]::Fg())).ProcessName
    $h500 = $orig.Substring(0, 22) + '02' + $orig.Substring(24, 166) + '02'
    @{ Profiles = @(@{ Name = 'Padrão'; Raw = $orig; Buttons = @('default', 'default', 'default', 'default', 'default', 'default', 'default'); Apps = @() }, @{ Name = 'Auto'; Raw = $h500; Buttons = @('default', 'default', 'macro:Teste', 'keys:17,67', 'default', 'default', 'default'); Apps = @(@($fg) + @(Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object { $_.ProcessName }) | Select-Object -Unique) })
        Macros = @(@{ Name = 'Teste'; Mode = 'once'; Count = 1; Steps = @(@{ D = 0; K = 135; U = $false }, @{ D = 20; K = 135; U = $true }) }); Active = 0; Pending = $false; AutoSwitch = $true; LowAlert = $false; TrayHintShown = $true; Original = $orig } | ConvertTo-Json -Depth 7 | Out-File "$dir\dados\perfis.json" -Encoding utf8
    $app = Start-Process "$dir\M800 Teste.exe" '--bandeja' -PassThru
    Test-That "perfil automatico ao detectar '$fg' (500 Hz no mouse)" (Wait-Mouse { param($h) (Get-Byte $h 11) -eq 2 -and (Get-Byte $h 95) -eq 2 })
    $k = Get-Keys; for ($i = 0; $i -lt 3 -and $k.Substring(18, 6) -ne '200106'; $i++) { $k = Get-Keys }
    Test-That 'botao lateral do perfil gravado no mouse (Ctrl+C)' ($k.Substring(18, 6) -eq '200106')
    [void][T]::GetAsyncKeyState(135); [void][T]::GetAsyncKeyState(4)
    [T]::mouse_event(0x20, 0, 0, 0, [IntPtr]::Zero); [T]::mouse_event(0x40, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 300
    Test-That 'botao do meio toca a macro' ([T]::GetAsyncKeyState(135) -ne 0)
    Test-That 'clique original do botao foi substituido' ([T]::GetAsyncKeyState(4) -eq 0)
    $app.Kill(); $app.WaitForExit(); & $probe --restore $orig | Out-Null; & $probe --setkeys $origKeys | Out-Null

    # --- A: interface
    Get-ChildItem "$dir\dados" | Remove-Item
    $app = Start-Process "$dir\M800 Teste.exe" -PassThru
    $cond = New-Object Windows.Automation.AndCondition (New-Object Windows.Automation.PropertyCondition $A::ProcessIdProperty, $app.Id), (New-Object Windows.Automation.PropertyCondition $A::ControlTypeProperty, ([Windows.Automation.ControlType]::Window))
    $w = $null; for ($i = 0; $i -lt 40 -and -not $w; $i++) { Start-Sleep -Milliseconds 200; $w = $A::RootElement.FindFirst('Children', $cond) }
    function Wait-Item([scriptblock]$get) { for ($i = 0; $i -lt 30; $i++) { $e = & $get; if ($e) { return $e }; Start-Sleep -Milliseconds 100 } }
    function Find($n) { Wait-Item { $w.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $A::NameProperty, $n)) } }
    function Radio($n) { Wait-Item { $w.FindFirst('Descendants', (New-Object Windows.Automation.AndCondition (New-Object Windows.Automation.PropertyCondition $A::NameProperty, $n), (New-Object Windows.Automation.PropertyCondition $A::ControlTypeProperty, ([Windows.Automation.ControlType]::RadioButton)))) } }
    function Set-Focus($e) { for ($i = 0; $i -lt 10; $i++) { try { $e.SetFocus(); return } catch { if ($i -eq 0) { Write-Host "      foco adiado: habilitado=$($e.Current.IsEnabled) fora-da-tela=$($e.Current.IsOffscreen) pagina=$((FindId 'PageTitle').Current.Name) janela na frente=$([T]::Fg() -eq $app.Id) status=$((FindId 'Status').Current.Name)" }; if ($e.Current.IsOffscreen) { Select-It (FindId 'Nav1') }; Start-Sleep -Milliseconds 500 } }; throw 'sem foco' }
    function FindId($n) { Wait-Item { $w.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $A::AutomationIdProperty, $n)) } }
    function Wait-Status($txt, $sec = 14) { $t = (Get-Date).AddSeconds($sec); do { if ((FindId 'Status').Current.Name -eq $txt) { return $true }; Start-Sleep -Milliseconds 100 } while ((Get-Date) -lt $t); return $false }
    function Select-It($e) { $e.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep -Milliseconds 80 }
    Select-It (Radio 'Botão de baixo'); Select-It (Radio 'Desativado')   # antes da leitura do mouse
    Test-That 'troca feita antes de conectar nao se perde' (Wait-Status 'Salvo no mouse' 20)
    Test-That 'e chegou ao mouse' ((Get-Keys).Substring(36, 6) -eq '000000')
    Select-It (Radio 'Próxima taxa'); [void](Wait-Status 'Salvando no mouse…' 2); [void](Wait-Status 'Salvo no mouse')
    $t0 = Get-Date; do { Start-Sleep -Milliseconds 200; $b = (FindId 'SideBattery').Current.Name } while ($b -eq '--' -and ((Get-Date) - $t0).TotalSeconds -lt 12)
    Test-That ("bateria aparece ($b em {0:N1}s)" -f ((Get-Date) - $t0).TotalSeconds) ($b -match '^\d+%$')
    Select-It (Radio 'Botão de DPI'); Select-It (Radio 'Mídia'); Select-It (Radio 'Silenciar'); [void](Wait-Status 'Salvando no mouse…' 2)
    Test-That 'troca de botao pela tela salva' (Wait-Status 'Salvo no mouse')
    $k = Get-Keys; Test-That 'botao de DPI vira Silenciar no mouse' ($k.Substring(30, 6) -eq '30E200' -and $k.Substring(0, 30) -eq $origKeys.Substring(0, 30) -and $k.Substring(36) -eq $origKeys.Substring(36))
    Select-It (Radio 'Mouse'); Select-It (Radio 'Próximo DPI'); [void](Wait-Status 'Salvando no mouse…' 2); [void](Wait-Status 'Salvo no mouse')
    Select-It (Radio 'Botão esquerdo'); Select-It (Radio 'Desativado'); Start-Sleep -Milliseconds 700
    Test-That 'recusa tirar o clique esquerdo' ((FindId 'Status').Current.Name -like 'Troca não feita*' -and (Get-Keys) -eq $origKeys)
    Select-It (FindId 'Nav1'); Start-Sleep -Milliseconds 300
    (Find 'Motion Sync').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    Test-That 'aviso de salvo' (Wait-Status 'Salvo no mouse')
    $h = Get-Mouse; Test-That 'Motion Sync mudou no mouse' ((Get-Byte $h 74) -ne (Get-Byte $orig 74))
    (Find 'Motion Sync').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle(); [void](Wait-Status 'Salvando no mouse…' 2); [void](Wait-Status 'Salvo no mouse')
    $v = Find 'Valor do nível 6'; Set-Focus $v; $v.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('6400'); Set-Focus (Find 'Valor do nível 1'); [void](Wait-Status 'Salvando no mouse…' 2)
    Test-That 'controle de DPI salva' (Wait-Status 'Salvo no mouse')
    $h = Get-Mouse; Test-That 'DPI 6400 no mouse' (((Get-Byte $h 61) + 256 * (Get-Byte $h 62)) -eq 6400)
    Select-It (FindId 'Nav3'); Start-Sleep -Milliseconds 300
    (FindId 'ProfileNew').GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 400
    Test-That 'novo perfil criado' ((FindId 'ProfileName').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq 'Perfil 2')
    function Invoke-It($e) { $e.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 250 }
    Select-It (FindId 'Nav2'); Start-Sleep -Milliseconds 300; Invoke-It (Find 'Nova macro'); [void][T]::GetAsyncKeyState(124); 
    Invoke-It (Find 'Gravar'); [void](Find 'Parar'); Start-Sleep -Milliseconds 200; [T]::Key(17, $false); Start-Sleep -Milliseconds 60; [T]::Key(124, $false); [T]::Key(124, $true); [T]::Key(17, $true); Start-Sleep -Milliseconds 200; Invoke-It (Find 'Parar')
    $m = @((Get-Content "$dir\dados\perfis.json" -Raw -Encoding UTF8 | ConvertFrom-Json).Macros[0].Steps); $txt = ($m | ForEach-Object { $(if ($_.U) { '-' } else { '+' }) + $_.K + '/' + $_.D }) -join ' '
    Test-That "grava macro pelo teclado: $txt" ($m.Count -eq 4 -and $m[1].K -eq 124 -and $m[1].D -ge 50 -and $m[3].U)
    Test-That 'teclas gravadas nao vazam para outros programas' ([T]::GetAsyncKeyState(124) -eq 0)
    Select-It (FindId 'Nav0'); Start-Sleep -Milliseconds 300; Select-It (Radio 'Lateral da frente'); Start-Sleep -Milliseconds 150; Select-It (Radio 'Teclado'); Start-Sleep -Milliseconds 250
    Set-Focus (Find 'Atalho personalizado'); for ($i = 0; $i -lt 20 -and -not (Find 'Atalho personalizado').Current.HasKeyboardFocus; $i++) { Start-Sleep -Milliseconds 100 }; Start-Sleep -Milliseconds 200; [T]::Key(17, $false); [T]::Key(16, $false); [T]::Key(123, $false); [T]::Key(123, $true); [T]::Key(16, $true); [T]::Key(17, $true)
    [void](Wait-Status 'Salvando no mouse…' 2); [void](Wait-Status 'Salvo no mouse'); $k = Get-Keys; Test-That "atalho digitado vai para o mouse ($($k.Substring(24, 6)))" ($k.Substring(24, 6) -eq '200345')
    Select-It (FindId 'Nav4'); Start-Sleep -Milliseconds 300; $cabo = [bool](Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match 'VID_320F&PID_225A' })
    $txt = (FindId 'BatText').Current.Name; Test-That "aviso do cabo aparece so no cabo (cabo=$cabo): $txt" (($txt -like '*No cabo, a porcentagem*') -eq $cabo)
    $w.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close(); Start-Sleep -Milliseconds 700
    Test-That 'fechar a janela mantem na bandeja' (-not $app.HasExited -and -not $A::RootElement.FindFirst('Children', $cond))
    $app.Refresh(); $c0 = $app.TotalProcessorTime.TotalMilliseconds; Start-Sleep 5; $app.Refresh(); $c = ($app.TotalProcessorTime.TotalMilliseconds - $c0) / 50
    Test-That ('escondido gasta {0:N1}% de um nucleo' -f $c) ($c -lt 2)
    $p2 = Start-Process "$dir\M800 Teste.exe" -PassThru; [void]$p2.WaitForExit(5000); Start-Sleep -Milliseconds 700
    Test-That 'abrir de novo mostra a mesma janela' ($p2.HasExited -and $A::RootElement.FindFirst('Children', $cond))
    Test-That 'sem erros internos' (-not (Test-Path "$dir\dados\erros.log"))
    if (Test-Path "$dir\dados\erros.log") { Get-Content "$dir\dados\erros.log" -TotalCount 12 }
    $app.Refresh(); "memoria: {0:N0} MB, CPU total {1:N1}s" -f ($app.WorkingSet64 / 1MB), $app.TotalProcessorTime.TotalSeconds
}
catch { $script:fail++; "FALHA teste interrompido: $_ (linha $($_.InvocationInfo.ScriptLineNumber))" }
finally {
    if ($app -and -not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
    & $probe --restore $orig | Out-Null; & $probe --setkeys $origKeys | Out-Null
    Test-That 'configuracao e botoes originais de volta' ((Get-Mouse) -eq $orig -and (Get-Keys) -eq $origKeys)
}
"falhas: $script:fail"; exit $script:fail
