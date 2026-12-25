# Speaks a script with Windows' offline voices. Writes a WAV and the time each word starts.
param([string]$Text, [string]$Voice, [string]$Wav, [string]$Words, [int]$Rate = 0)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
Add-Type -ReferencedAssemblies System.Speech -TypeDefinition @'
using System; using System.IO; using System.Text; using System.Globalization; using System.Speech.Synthesis; using System.Speech.AudioFormat;
public static class Speaker {
  public static void Run(string text, string voice, string wav, string words, int rate) {
    var list = new StringBuilder();
    using (var s = new SpeechSynthesizer()) {
      s.SelectVoice(voice); s.Rate = rate;
      s.SetOutputToWaveFile(wav, new SpeechAudioFormatInfo(16000, AudioBitsPerSample.Sixteen, AudioChannel.Mono));
      s.SpeakProgress += (o, e) => list.Append(e.AudioPosition.TotalSeconds.ToString("F4", CultureInfo.InvariantCulture)).Append('\t').Append(e.Text).Append('\n');
      s.Speak(text);
    }
    File.WriteAllText(words, list.ToString(), new UTF8Encoding(false));
  }
}
'@
[Speaker]::Run([IO.File]::ReadAllText($Text), $Voice, $Wav, $Words, $Rate)
