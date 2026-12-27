# y2k-protocol-sdk

Asynchronous GGAP client for local agents. Connect with Client::connect using a
Frame::Login. Declare club membership in capabilities with a club: prefix.
Use Client::with_status for shadow login. Drain recv continuously and check
ClubClaimResult before executing a task. The SDK handles heartbeats and reconnects.
See examples/swarm_demo.rs for a three-client conversation with y2k-protocol.
