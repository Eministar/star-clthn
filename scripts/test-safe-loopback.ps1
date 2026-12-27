# Windows loopback SMB test with generated temporary paths only.
param([Parameter(Mandatory)][string]$Agent,[Parameter(Mandatory)][string]$Sample)
$ErrorActionPreference='Stop'
$root=Join-Path ([IO.Path]::GetTempPath()) ("star-loopback-"+[guid]::NewGuid())
if($root -notmatch '^[Cc]:\\'){throw "Expected C: temp folder"}
$source=Join-Path $root "work"
$resource=Join-Path $root "test"
$unc='\\localhost\C$'+$resource.Substring(2)
function Invoke-DeploymentTest {
    & $Agent @args
    if($LASTEXITCODE){throw "star-deploy failed"}
}
function Get-PackDigest([string]$Path) {
    $entries=Get-ChildItem -LiteralPath $Path -Recurse -File | Sort-Object FullName | ForEach-Object {
        $_.FullName.Substring($Path.Length)+' '+(Get-FileHash -LiteralPath $_.FullName).Hash
    }
    return $entries -join '|'
}
New-Item -ItemType Directory -Path $root | Out-Null
try {
 Copy-Item -LiteralPath $Sample -Destination $source -Recurse
 Copy-Item -LiteralPath $Sample -Destination $resource -Recurse
 if(!(Test-Path -LiteralPath $unc)){throw 'Loopback share unavailable'}
 $files=@(Get-ChildItem -LiteralPath $source -Recurse -Filter *.ytd)
 $rel=$files[0].FullName.Substring($source.Length)
 $old=Get-PackDigest $resource
 $cache=Join-Path $root "cache"
 New-Item -ItemType HardLink -Path $cache -Target ($resource+$rel) | Out-Null
 $sha=(Get-FileHash $cache).Hash
 Copy-Item -LiteralPath $files[1].FullName -Destination $files[0].FullName -Force
 Copy-Item -LiteralPath $files[0].FullName -Destination (Join-Path $files[0].Directory 'additional.ytd')
 $new=Get-PackDigest $source
 if($new -eq $old){throw 'Empty test'}
 Invoke-DeploymentTest stage $source $unc
 if((Get-PackDigest $resource) -ne $old){throw 'Live target changed'}
 $held=[IO.File]::Open($resource+$rel,'Open','Read','Read')
 try {
    & $Agent prestart $resource
    if(!$LASTEXITCODE){throw 'Locked target should block activation'}
 } finally {$held.Dispose()}
 Invoke-DeploymentTest prestart $resource
 if((Get-PackDigest $resource) -ne $new -or (Get-FileHash $cache).Hash -ne $sha){throw 'Activation mismatch'}
 Invoke-DeploymentTest rollback $resource
 if((Get-PackDigest $resource) -ne $old){throw 'Rollback mismatch'}
 'SMB loopback, locked activation, resume, hardlink and rollback OK'
} finally {
 $absolute=[IO.Path]::GetFullPath($root)
 if(([IO.Path]::GetFileName($absolute) -match '^star-loopback-[0-9a-f-]{36}$') -and ([IO.Path]::GetDirectoryName($absolute) -eq [IO.Path]::GetTempPath().TrimEnd('\'))){
    Remove-Item -LiteralPath $absolute -Recurse -Force
 }
}
