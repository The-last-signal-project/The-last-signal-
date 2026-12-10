from ..packet import Packet, PacketType


class PingPacket(Packet):

    def __init__(self, payload=b""):

        super().__init__(
            PacketType.PING,
            payload,
        )
    @classmethod
    def from_payload(cls, payload):

        return cls(
            payload.decode("utf-8")
        )
