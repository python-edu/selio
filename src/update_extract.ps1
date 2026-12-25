$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($env:SELIO_UPDATE_ARCHIVE)
    try {
        foreach ($name in @('RELEASE.txt', 'selio.exe', 'selio-launcher.exe')) {
            $entries = @($zip.Entries | Where-Object { $_.FullName -ceq $name })
            $limit = if ($name -eq 'RELEASE.txt') { 65536 } else { 67108864 }
            if ($entries.Count -ne 1 -or $entries[0].Length -le 0 -or $entries[0].Length -gt $limit) {
                throw 'Missing, duplicate or oversized archive member.'
            }
            $entry = $entries[0]
            $source = $entry.Open()
            try {
                $destination = [IO.File]::Open((Join-Path $env:SELIO_UPDATE_STAGE $name), 'CreateNew', 'Write', 'None')
                try {
                    $buffer = New-Object byte[] 65536
                    $total = 0L
                    while (($count = $source.Read($buffer, 0, $buffer.Length)) -gt 0) {
                        $total += $count
                        if ($total -gt $limit) { throw 'Archive member exceeds limit.' }
                        $destination.Write($buffer, 0, $count)
                    }
                    if ($total -ne $entry.Length) { throw 'Archive length mismatch.' }
                } finally { $destination.Dispose() }
            } finally { $source.Dispose() }
        }
    } finally { $zip.Dispose() }
} catch { exit 1 }
