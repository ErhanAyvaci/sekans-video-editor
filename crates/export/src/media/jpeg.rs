use std::io::{self, BufRead, Read};

/// Reads the next picture from a sequence of JPEG files without any separator. Returns `false`
/// at the end; a picture that is cut off counts as the end.
pub(super) fn next_jpeg(input: &mut impl BufRead, jpeg: &mut Vec<u8>) -> io::Result<bool> {
    match read_jpeg(input, jpeg) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

fn read_jpeg(input: &mut impl BufRead, jpeg: &mut Vec<u8>) -> io::Result<()> {
    const START_OF_SCAN: u8 = 0xda;
    const END: u8 = 0xd9;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "not a JPEG file");

    jpeg.clear();
    take(input, jpeg, 2)?;
    if jpeg[..] != [0xff, 0xd8] {
        return Err(invalid());
    }
    // Segments with a length, which may contain anything.
    loop {
        let at = jpeg.len();
        take(input, jpeg, 4)?;
        let [0xff, marker, high, low] = jpeg[at..] else {
            return Err(invalid());
        };
        let length = usize::from(u16::from_be_bytes([high, low]));
        take(input, jpeg, length.checked_sub(2).ok_or_else(invalid)?)?;
        if marker == START_OF_SCAN {
            break;
        }
    }
    // In the picture data the end marker cannot appear by chance.
    loop {
        if input.read_until(0xff, jpeg)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        // Any number of ff bytes may come before a marker.
        while jpeg.last() == Some(&0xff) {
            take(input, jpeg, 1)?;
        }
        if jpeg.last() == Some(&END) {
            return Ok(());
        }
    }
}

fn take(input: &mut impl BufRead, jpeg: &mut Vec<u8>, count: usize) -> io::Result<()> {
    if input.take(count as u64).read_to_end(jpeg)? == count {
        Ok(())
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_pictures_and_drops_a_cut_one() {
        // The comment holds an end marker, the data a stuffed ff and a restart marker.
        let one = [
            0xff, 0xd8, 0xff, 0xfe, 0, 4, 0xff, 0xd9, 0xff, 0xda, 0, 3, 7, 1, 0xff, 0, 0xff, 0xd0,
            2, 0xff, 0xd9,
        ];
        let data = [&one[..], &one[..], &one[..9]].concat();
        let mut input = &data[..];
        let mut jpeg = Vec::new();
        for _ in 0..2 {
            assert!(next_jpeg(&mut input, &mut jpeg).unwrap());
            assert_eq!(jpeg, one);
        }
        assert!(!next_jpeg(&mut input, &mut jpeg).unwrap());
        assert!(next_jpeg(&mut &b"RIFF"[..], &mut jpeg).is_err());
    }
}
