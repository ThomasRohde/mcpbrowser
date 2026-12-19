# Windows-to-Windows OLE test fixture. Run with powershell.exe -STA.
# The file payload is only a generated text file in the specified test run.
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$out=(Resolve-Path -LiteralPath $OutputDirectory).Path
$note=Join-Path $out 'Harbour notes.txt'
[IO.File]::WriteAllText($note,'Only open this after pressing Enter.')
$form=[Windows.Forms.Form]::new()
$form.Text="Ternlet transfer fixture $PID"
$form.ClientSize=[Drawing.Size]::new(380,365)
$form.Font=[Drawing.Font]::new('Segoe UI',11)
$form.StartPosition='Manual'
$form.Location=[Drawing.Point]::new(1580,100)
$form.AutoScaleMode='None'

$payloads=@(
    'Copenhagen from another application',
    'https://example.org/transfer?from=Windows',
    'javascript:void(0)',
    $note
)
for ($i=0; $i -lt $payloads.Length; $i++) {
    $label=[Windows.Forms.Label]::new()
    $label.Text=@('Drag plain text','Drag address','Drag rejected script','Drag local file')[$i]
    $label.Tag=$i
    $label.SetBounds(18,(15+60*$i),344,45)
    $label.BackColor=[Drawing.Color]::AliceBlue
    $label.TextAlign=[Drawing.ContentAlignment]::MiddleCenter
    $label.add_MouseDown({
        param($sender,$eventArgs)
        if ($eventArgs.Button -ne [Windows.Forms.MouseButtons]::Left) {return}
        $index=[int]$sender.Tag
        $data=[Windows.Forms.DataObject]::new()
        if ($index -eq 3) {
            $data.SetData([Windows.Forms.DataFormats]::FileDrop,$false,[string[]]@($note))
        } else {
            $data.SetData([Windows.Forms.DataFormats]::UnicodeText,$false,[string]$payloads[$index])
        }
        [void]$sender.DoDragDrop($data,[Windows.Forms.DragDropEffects]::Copy)
    })
    $form.Controls.Add($label)
}
$target=[Windows.Forms.Label]::new()
$target.AllowDrop=$true
$target.SetBounds(18,255,344,86)
$target.Text='Drop an address here'
$target.TextAlign=[Drawing.ContentAlignment]::MiddleCenter
$target.BackColor=[Drawing.Color]::Honeydew
$target.add_DragEnter({
    param($sender,$eventArgs)
    if ($eventArgs.Data.GetDataPresent([Windows.Forms.DataFormats]::UnicodeText)) {
        $eventArgs.Effect=[Windows.Forms.DragDropEffects]::Copy
    }
})
$target.add_DragDrop({
    param($sender,$eventArgs)
    $value=$eventArgs.Data.GetData([Windows.Forms.DataFormats]::UnicodeText)
    $sender.Text=$value
    [IO.File]::WriteAllText((Join-Path $out 'received.txt'),[string]$value)
})
$form.Controls.Add($target)
[Windows.Forms.Application]::Run($form)
