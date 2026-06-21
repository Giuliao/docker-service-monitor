const DONE_MARKER: &[u8] = b"data: [DONE]";

#[derive(Debug, Default)]
pub struct DoneDetector {
    tail: Vec<u8>,
    seen: bool,
}

impl DoneDetector {
    pub fn observe(&mut self, chunk: &[u8]) -> bool {
        if self.seen {
            return true;
        }
        if contains(chunk, DONE_MARKER) {
            self.seen = true;
            return true;
        }

        let prefix_len = chunk.len().min(DONE_MARKER.len().saturating_sub(1));
        let mut boundary = Vec::with_capacity(self.tail.len() + prefix_len);
        boundary.extend_from_slice(&self.tail);
        boundary.extend_from_slice(&chunk[..prefix_len]);
        if contains(&boundary, DONE_MARKER) {
            self.seen = true;
            return true;
        }

        let keep = DONE_MARKER.len().saturating_sub(1).min(chunk.len());
        self.tail.clear();
        self.tail.extend_from_slice(&chunk[chunk.len() - keep..]);
        false
    }

    pub fn seen(&self) -> bool {
        self.seen
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_marker_in_one_chunk() {
        let mut detector = DoneDetector::default();
        assert!(detector.observe(b"data: [DONE]\n\n"));
        assert!(detector.seen());
    }

    #[test]
    fn detects_marker_across_chunks() {
        let mut detector = DoneDetector::default();
        assert!(!detector.observe(b"data: [DO"));
        assert!(detector.observe(b"NE]\n\n"));
    }

    #[test]
    fn does_not_retain_large_chunks() {
        let mut detector = DoneDetector::default();
        assert!(!detector.observe(&vec![b'x'; 1024 * 1024]));
        assert!(detector.tail.len() < DONE_MARKER.len());
    }
}
