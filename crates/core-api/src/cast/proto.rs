//! Cast v2 -protokollan kehys: 4 tavun pituus (big-endian) ja protobuf-viesti
//! `CastMessage`. Viestissä on vain seitsemän kenttää, joten se koodataan käsin
//! ilman protobuf-kirjastoa. Hyötykuorma on aina JSON-merkkijono (payload_utf8).
//!
//! ```text
//! message CastMessage {
//!   required ProtocolVersion protocol_version = 1;  // 0 = CASTV2_1_0
//!   required string source_id = 2;
//!   required string destination_id = 3;
//!   required string namespace = 4;
//!   required PayloadType payload_type = 5;          // 0 = STRING, 1 = BINARY
//!   optional string payload_utf8 = 6;
//!   optional bytes payload_binary = 7;
//! }
//! ```

use anyhow::{Result, anyhow, bail};

/// Cast-laitteiden viestin enimmäiskoko.
pub const MAX_MESSAGE: usize = 64 * 1024;

pub const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
pub const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
pub const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
pub const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastMessage {
    pub source_id: String,
    pub destination_id: String,
    pub namespace: String,
    /// JSON-merkkijono. Binäärikuormaa (laitteen tunnistus) ei käytetä.
    pub payload: String,
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_str(out: &mut Vec<u8>, field: u32, s: &str) {
    put_varint(out, u64::from(field << 3 | 2));
    put_varint(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

/// Koodaa viestin kehykseksi (pituus + protobuf).
pub fn encode(m: &CastMessage) -> Vec<u8> {
    let mut body = Vec::with_capacity(64 + m.namespace.len() + m.payload.len());
    body.extend_from_slice(&[0x08, 0x00]); // protocol_version = CASTV2_1_0
    put_str(&mut body, 2, &m.source_id);
    put_str(&mut body, 3, &m.destination_id);
    put_str(&mut body, 4, &m.namespace);
    body.extend_from_slice(&[0x28, 0x00]); // payload_type = STRING
    put_str(&mut body, 6, &m.payload);
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut v: u64 = 0;
    for shift in (0..64).step_by(7) {
        let b = *buf.get(*pos).ok_or_else(|| anyhow!("katkennut varint"))?;
        *pos += 1;
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    bail!("liian pitkä varint")
}

/// Purkaa protobuf-viestin (ilman pituuskenttää). Tuntemattomat kentät ohitetaan.
pub fn decode(buf: &[u8]) -> Result<CastMessage> {
    let mut pos = 0;
    let (mut source_id, mut destination_id, mut namespace, mut payload) = (None, None, None, None);
    let mut payload_type = 0u64;
    while pos < buf.len() {
        let key = read_varint(buf, &mut pos)?;
        let (field, wire) = (key >> 3, key & 7);
        match wire {
            0 => {
                let v = read_varint(buf, &mut pos)?;
                if field == 5 {
                    payload_type = v;
                }
            }
            2 => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = pos.checked_add(len).filter(|e| *e <= buf.len()).ok_or_else(|| anyhow!("katkennut kenttä"))?;
                let bytes = &buf[pos..end];
                pos = end;
                let text = || String::from_utf8(bytes.to_vec()).map_err(|_| anyhow!("kenttä ei ole UTF-8:aa"));
                match field {
                    2 => source_id = Some(text()?),
                    3 => destination_id = Some(text()?),
                    4 => namespace = Some(text()?),
                    6 => payload = Some(text()?),
                    _ => {}
                }
            }
            1 => pos = pos.checked_add(8).filter(|p| *p <= buf.len()).ok_or_else(|| anyhow!("katkennut 64-bittinen kenttä"))?,
            5 => pos = pos.checked_add(4).filter(|p| *p <= buf.len()).ok_or_else(|| anyhow!("katkennut 32-bittinen kenttä"))?,
            w => bail!("tuntematon kenttätyyppi {w}"),
        }
    }
    if payload_type != 0 {
        bail!("binäärikuormaa ei tueta");
    }
    Ok(CastMessage {
        source_id: source_id.ok_or_else(|| anyhow!("source_id puuttuu"))?,
        destination_id: destination_id.ok_or_else(|| anyhow!("destination_id puuttuu"))?,
        namespace: namespace.ok_or_else(|| anyhow!("namespace puuttuu"))?,
        payload: payload.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viesti() -> CastMessage {
        CastMessage {
            source_id: "sender-0".into(),
            destination_id: "receiver-0".into(),
            namespace: NS_HEARTBEAT.into(),
            payload: r#"{"type":"PING"}"#.into(),
        }
    }

    #[test]
    fn koodaus_ja_purku() {
        let m = viesti();
        let frame = encode(&m);
        let len = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(len, frame.len() - 4);
        assert_eq!(decode(&frame[4..]).unwrap(), m);
    }

    #[test]
    fn tunnettu_tavujono() {
        // Käsin laskettu protobuf-koodaus: kentät 1–6 järjestyksessä, pituus 16 tavua.
        let m = CastMessage {
            source_id: "s".into(),
            destination_id: "d".into(),
            namespace: "n".into(),
            payload: "p".into(),
        };
        assert_eq!(
            encode(&m),
            vec![0, 0, 0, 16, 0x08, 0x00, 0x12, 1, b's', 0x1a, 1, b'd', 0x22, 1, b'n', 0x28, 0x00, 0x32, 1, b'p']
        );
    }

    #[test]
    fn pitka_kuorma_ja_varint() {
        let mut m = viesti();
        m.payload = "x".repeat(300);
        let frame = encode(&m);
        assert_eq!(decode(&frame[4..]).unwrap().payload.len(), 300);
    }

    #[test]
    fn tuntemattomat_kentat_ohitetaan() {
        let mut body = encode(&viesti())[4..].to_vec();
        // kenttä 9, fixed32 ja kenttä 10, varint
        body.extend_from_slice(&[0x4d, 1, 2, 3, 4, 0x50, 0x96, 0x01]);
        assert_eq!(decode(&body).unwrap(), viesti());
    }

    #[test]
    fn rikkinainen_viesti() {
        let frame = encode(&viesti());
        assert!(decode(&frame[4..frame.len() - 3]).is_err());
        assert!(decode(&[0x12, 0x05, b'a']).is_err());
        // binäärikuorma
        let mut body = frame[4..].to_vec();
        let i = body.iter().position(|b| *b == 0x28).unwrap();
        body[i + 1] = 1;
        assert!(decode(&body).is_err());
    }
}
