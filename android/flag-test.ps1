# Telefondaki Roblox, dışarıdan verilen ayarları okuyor mu?
#
# USB ile bağlı telefonda Roblox'u üç kez açar: ayarsız, gri gökyüzü ayarıyla ve
# yine ayarsız. Gökyüzü yalnızca ortadakinde griyse ayarlar çalışıyor demektir.
# Roblox'un izin verdiği bir ayar kullanılır, uygulamanın kendisi değiştirilmez.
#
# Çalıştır: powershell -ExecutionPolicy Bypass -File android\flag-test.ps1
param(
    [string]$Adb,
    # Crossroads, gökyüzü hemen görünen eski bir Roblox haritası
    [long]$Place = 1818
)
$ErrorActionPreference = "Stop"

$app = "com.roblox.client"
$file = "/data/local/tmp/ClientAppSettings.json"
$backup = "/data/local/tmp/ClientAppSettings.cheesestrap-yedek"
$out = Join-Path $PSScriptRoot "flag-test-sonuc"

if (-not $Adb) {
    $near = Join-Path $PSScriptRoot "platform-tools\adb.exe"
    $found = Get-Command adb -ErrorAction SilentlyContinue
    if (Test-Path $near) { $Adb = $near }
    elseif ($found) { $Adb = $found.Source }
    else { throw "adb yok. Google'ın platform-tools paketini $PSScriptRoot içine açın." }
}

# Telefonda bir komut çalıştırır, hata olursa durur.
function Invoke-Phone([string]$Command) {
    $text = & $Adb shell $Command
    if ($LASTEXITCODE -ne 0) { throw "telefonda olmadı: $Command $text" }
    $text
}

function Set-Flags([string]$Json) {
    if (-not $Json) { Invoke-Phone "rm -f $file" | Out-Null; return }
    $local = [IO.Path]::GetTempFileName()
    try {
        [IO.File]::WriteAllText($local, $Json)
        & $Adb push $local $file | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "ayar dosyası telefona yazılamadı." }
    } finally { Remove-Item $local -Force }
    Invoke-Phone "chmod 644 $file" | Out-Null
    $there = (Invoke-Phone "cat $file") -join ""
    if ($there -ne $Json) { throw "telefondaki ayar dosyası farklı: $there" }
}

# Roblox'u baştan açar, ekran görüntüsü alır ve gökyüzünü sorar.
function Test-Round([string]$Name, [string]$Json) {
    Write-Host ""
    Write-Host "== $Name =="
    Invoke-Phone "am force-stop $app" | Out-Null
    Set-Flags $Json
    Invoke-Phone "am start -a android.intent.action.VIEW -d 'roblox://experiences/start?placeId=$Place' $app" | Out-Null
    Read-Host "Haritaya girince kamerayı gökyüzüne çevir, sonra burada Enter'a bas" | Out-Null
    $shot = "/data/local/tmp/cheesestrap-test.png"
    Invoke-Phone "screencap -p $shot" | Out-Null
    & $Adb pull $shot (Join-Path $out "$Name.png") | Out-Null
    if ($LASTEXITCODE -ne 0) { Write-Host "ekran görüntüsü alınamadı, sorun değil." }
    Invoke-Phone "rm -f $shot" | Out-Null
    while ($true) {
        $a = (Read-Host "Gökyüzü düz gri mi? (e/h)").Trim().ToLowerInvariant()
        if ($a -eq "e") { return $true }
        if ($a -eq "h") { return $false }
    }
}

$devices = @(& $Adb devices | Select-Object -Skip 1 | Where-Object { $_.Trim() })
if ($devices.Count -eq 0) { throw "telefon görünmüyor. Kabloyu tak ve USB hata ayıklamayı aç." }
if ($devices.Count -gt 1) { throw "birden fazla cihaz bağlı, yalnızca telefonu bırak." }
if ($devices[0] -notmatch "\sdevice\b") { throw "telefon izin bekliyor, ekranındaki soruya izin ver." }

$version = (& $Adb shell "dumpsys package $app") -match "versionName=" | Select-Object -First 1
if (-not $version) { throw "telefonda Roblox kurulu değil." }
$version = $version.Trim() -replace "versionName=", ""
$android = "$(Invoke-Phone 'getprop ro.build.version.release')".Trim()
Write-Host "Android $android, Roblox $version"

New-Item -ItemType Directory -Force $out | Out-Null
# başka bir uygulamanın koyduğu ayarlar kaybolmasın, yarım kalan bir testinki de
Invoke-Phone "if [ -f $file ] && [ ! -f $backup ]; then mv $file $backup; fi" | Out-Null
try {
    $before = Test-Round "1-ayarsiz" ""
    $with = Test-Round "2-gri-gokyuzu" '{"FFlagDebugSkyGray":"True"}'
    $after = Test-Round "3-yine-ayarsiz" ""
} finally {
    & $Adb shell "am force-stop $app; rm -f $file; if [ -f $backup ]; then mv $backup $file; fi" | Out-Null
    if ($LASTEXITCODE -eq 0) { Write-Host "`ntelefon eski haline döndü." }
    else { Write-Host "`ntemizlik yapılamadı, telefonda şunu sil: $file" }
}

$result = if ($with -and -not $before -and -not $after) { "ÇALIŞIYOR: Roblox ayarı okudu." }
elseif (-not $with) { "ÇALIŞMIYOR: ayar verildi ama gökyüzü değişmedi." }
else { "BELLİ DEĞİL: gökyüzü ayarsızken de griydi, başka bir haritayla dene (-Place)." }
$result = "$result (Android $android, Roblox $version)"
[IO.File]::WriteAllText((Join-Path $out "sonuc.txt"), $result)
Write-Host "`n$result"
Write-Host "Görüntüler: $out"
