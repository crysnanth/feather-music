# Instala cada edição em um Windows de verdade e confere se o programa continua aberto.
# Uso: ./testar-instaladores.ps1 pasta-dos-instaladores
param([Parameter(Mandatory)][string]$Pasta)
$ErrorActionPreference = 'Stop'
foreach ($nome in 'Feather Music', 'Feather Standalone') {
  $instalador = @(Get-ChildItem "$Pasta/Instalar-$($nome -replace ' ', '-')-*.exe")
  if ($instalador.Count -ne 1) { throw "Esperado um instalador de $nome, achados $($instalador.Count)." }
  $p = Start-Process $instalador[0].FullName -ArgumentList '/S' -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "O instalador de $nome terminou com o código $($p.ExitCode)." }
  $programa = Start-Process "$env:LOCALAPPDATA\Programs\$nome\$nome.exe" -PassThru
  $null = $programa.Handle # Sem isto, o PowerShell perde o código de saída.
  if ($programa.WaitForExit(15000)) {
    throw ('{0} fechou sozinho com o código 0x{1:x8}.' -f $nome, $programa.ExitCode)
  }
  Write-Output "$nome continua aberto após 15 segundos."
  if ($nome -eq 'Feather Music') {
    # "Reiniciar e atualizar": o instalador espera o programa fechar e o abre de novo.
    $p = Start-Process $instalador[0].FullName -ArgumentList '/S', '/ABRIR' -PassThru
    $null = $p.Handle
    if ($p.WaitForExit(3000)) { throw 'O instalador não esperou o programa fechar.' }
    $programa.Kill()
    if (-not $p.WaitForExit(40000) -or $p.ExitCode -ne 0) { throw 'A atualização não terminou.' }
    Start-Sleep 10
    $programa = @(Get-Process $nome -ErrorAction SilentlyContinue)
    if ($programa.Count -ne 1) { throw "Esperado um $nome aberto depois da atualização, achados $($programa.Count)." }
    Write-Output "$nome abriu sozinho depois da atualização."
    $programa[0].Kill()
    $programa[0].WaitForExit()
    # Sem /ABRIR, a atualização ao fechar não abre o programa.
    $p = Start-Process $instalador[0].FullName -ArgumentList '/S' -Wait -PassThru
    Start-Sleep 3
    if (Get-Process $nome -ErrorAction SilentlyContinue) { throw "$nome abriu sem ser pedido." }
  } else {
    $programa.Kill()
  }
}
