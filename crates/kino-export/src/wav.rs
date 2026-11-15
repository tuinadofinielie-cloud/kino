//! Écriture d'un WAV en flottants 32 bits, au fil de l'eau.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

pub struct WavWriter {
    file: BufWriter<File>,
    channels: u16,
    data_bytes: u64,
}

impl WavWriter {
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> std::io::Result<WavWriter> {
        let mut file = BufWriter::new(File::create(path)?);
        let block = channels as u32 * 4;
        file.write_all(b"RIFF")?;
        file.write_all(&0u32.to_le_bytes())?; // complété à la fin
        file.write_all(b"WAVEfmt ")?;
        file.write_all(&16u32.to_le_bytes())?;
        file.write_all(&3u16.to_le_bytes())?; // flottants IEEE
        file.write_all(&channels.to_le_bytes())?;
        file.write_all(&sample_rate.to_le_bytes())?;
        file.write_all(&(sample_rate * block).to_le_bytes())?;
        file.write_all(&(block as u16).to_le_bytes())?;
        file.write_all(&32u16.to_le_bytes())?;
        file.write_all(b"data")?;
        file.write_all(&0u32.to_le_bytes())?; // complété à la fin
        Ok(WavWriter { file, channels, data_bytes: 0 })
    }

    /// Échantillons entrelacés.
    pub fn write(&mut self, samples: &[f32]) -> std::io::Result<()> {
        debug_assert_eq!(samples.len() % self.channels as usize, 0);
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.file.write_all(&bytes)?;
        self.data_bytes += bytes.len() as u64;
        Ok(())
    }

    /// Écrit les tailles dans l'en-tête et ferme le fichier.
    pub fn finish(mut self) -> std::io::Result<()> {
        let data = u32::try_from(self.data_bytes)
            .map_err(|_| std::io::Error::other("son trop long pour un WAV (plus de 4 Go)"))?;
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&(36 + data).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&data.to_le_bytes())?;
        self.file.flush()?;
        self.file.get_ref().sync_all()
    }
}
