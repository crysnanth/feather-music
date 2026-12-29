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
  $programa.Kill()
}
