from ..packet import Packet, PacketType


class PingPacket(Packet):

    def __init__(self, payload=b""):

        super().__init__(
            PacketType.PING,
            payload,
        )
