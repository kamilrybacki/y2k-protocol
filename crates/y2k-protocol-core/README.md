# y2k-protocol-core

Transport-independent GGAP frames, profiles and status types for y2k-protocol.
One text message contains one JSON object. Use Frame::encode and Frame::decode
for validation, including a 255-character status limit and exclusive routing
to a direct recipient or conference. An LF is emitted, LF and CRLF are accepted.
