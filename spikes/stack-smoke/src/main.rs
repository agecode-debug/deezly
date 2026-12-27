//! Isolated G1 stack probe (AGENT.md §5.3). Not product code.
//! No network calls to real providers, no real credentials, no real decryption keys.

#![forbid(unsafe_code)]

fn main() {}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;

    use cbc::cipher::block_padding::Pkcs7;
    use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
    use cpal::traits::{DeviceTrait, HostTrait};
    use md5::{Digest, Md5};
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::io::MediaSourceStream;

    #[test]
    fn md5_known_vector() {
        let digest = Md5::digest(b"abc");
        assert_eq!(
            digest.as_slice(),
            &[
                0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
                0x7f, 0x72
            ]
        );
    }

    #[test]
    fn blowfish_cbc_roundtrip() {
        type Enc = cbc::Encryptor<blowfish::Blowfish>;
        type Dec = cbc::Decryptor<blowfish::Blowfish>;

        let key = [0x11u8; 16];
        let iv = [0x22u8; 8];
        let plaintext = b"deezly synthetic data";
        let len = plaintext.len();
        let mut buf = [0u8; 32];
        buf[..len].copy_from_slice(plaintext);

        let mut ciphertext = Enc::new_from_slices(&key, &iv)
            .expect("cipher init")
            .encrypt_padded::<Pkcs7>(&mut buf, len)
            .expect("encrypt")
            .to_vec();
        let recovered = Dec::new_from_slices(&key, &iv)
            .expect("decrypt init")
            .decrypt_padded::<Pkcs7>(&mut ciphertext)
            .expect("decrypt")
            .to_vec();
        assert_eq!(recovered, plaintext);
    }

    fn wav_mono_i16(samples: &[i16], sample_rate: u32) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            out.extend_from_slice(&sample.to_le_bytes());
        }
        out
    }

    #[test]
    fn symphonia_decodes_synthetic_wav() {
        let samples: Vec<i16> = (0..800).map(|i| ((i % 64) as i16 - 32) * 64).collect();
        let wav = wav_mono_i16(&samples, 8_000);

        let mss = MediaSourceStream::new(Box::new(Cursor::new(wav)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("wav");
        let mut format = symphonia::default::get_probe()
            .probe(&hint, mss, Default::default(), Default::default())
            .expect("probe wav");

        let (track_id, mut decoder) = {
            let track = format
                .tracks()
                .iter()
                .find(|t| t.codec_params.as_ref().and_then(|p| p.audio()).is_some())
                .expect("audio track");
            let params = track
                .codec_params
                .as_ref()
                .and_then(|p| p.audio())
                .expect("audio codec parameters");
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(params, &Default::default())
                .expect("audio decoder");
            (track.id, decoder)
        };

        let mut decoded_samples = 0usize;
        while let Some(packet) = format.next_packet().expect("next packet") {
            if packet.track_id != track_id {
                continue;
            }
            let audio = decoder.decode(&packet).expect("decode packet");
            decoded_samples += audio.samples_interleaved();
        }
        assert_eq!(decoded_samples, samples.len());
    }

    #[test]
    fn cpal_default_output_stream_builds() {
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            eprintln!("skipped: no default output device");
            return;
        };
        let supported = device.default_output_config().expect("default output config");
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let stream_config = config.clone();
        let err_cb = |err| eprintln!("stream error: {err}");
        let _stream = match sample_format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                stream_config,
                |data: &mut [f32], _| data.fill(0.0),
                err_cb,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                stream_config.clone(),
                |data: &mut [i16], _| data.fill(0),
                err_cb,
                None,
            ),
            other => {
                eprintln!("skipped: default sample format {other:?} not handled in spike");
                return;
            }
        }
        .expect("build output stream");
        eprintln!("built silent output stream: {config:?}");
    }

    #[test]
    fn sqlite_roundtrip_and_user_version() {
        let conn = rusqlite::Connection::open_in_memory().expect("open sqlite");
        conn.execute_batch(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )
        .expect("schema");
        conn.execute("INSERT INTO t (name) VALUES (?1)", ["queue"])
            .expect("insert");
        let name: String = conn
            .query_row("SELECT name FROM t WHERE id = 1", [], |row| row.get(0))
            .expect("select");
        assert_eq!(name, "queue");
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("version");
        assert_eq!(version, 1);
    }

    #[test]
    fn keychain_generic_password_roundtrip() {
        let service = format!("app.deezly.spike.test.{}", std::process::id());
        let account = "probe";
        let secret = b"probe-secret-not-a-real-credential";

        use security_framework::passwords::{
            PasswordOptions, delete_generic_password, generic_password, set_generic_password,
        };

        set_generic_password(&service, account, secret).expect("set generic password");
        let read = generic_password(PasswordOptions::new_generic_password(&service, account))
            .expect("read generic password");
        assert_eq!(read.as_slice(), secret);
        delete_generic_password(&service, account).expect("delete generic password");
        assert!(
            generic_password(PasswordOptions::new_generic_password(&service, account)).is_err(),
            "entry must be gone after delete"
        );
    }

    #[test]
    fn reqwest_client_and_tokio_runtime_build() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("reqwest client");
            drop(client);
        });
    }

    #[async_trait::async_trait]
    trait Echo: Send + Sync {
        async fn echo(&self, value: u8) -> u8;
    }

    struct PlusOne;

    #[async_trait::async_trait]
    impl Echo for PlusOne {
        async fn echo(&self, value: u8) -> u8 {
            value + 1
        }
    }

    #[test]
    fn async_trait_object_and_cancellation_token() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async {
            let echo: std::sync::Arc<dyn Echo> = std::sync::Arc::new(PlusOne);
            let handle = {
                let echo = echo.clone();
                tokio::spawn(async move { echo.echo(1).await })
            };
            assert_eq!(handle.await.expect("join"), 2);

            let token = tokio_util::sync::CancellationToken::new();
            token.cancel();
            assert!(token.is_cancelled());
        });
    }

    #[test]
    fn rtrb_spsc_roundtrip() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::<f32>::new(4);
        producer.push(0.5).expect("push sample");
        assert_eq!(consumer.pop().expect("pop sample"), 0.5);
    }

    #[test]
    fn zeroize_compiles() {
        use zeroize::Zeroize;
        let mut bytes = [0xabu8; 16];
        bytes.zeroize();
        assert_eq!(bytes, [0u8; 16]);
    }
}
