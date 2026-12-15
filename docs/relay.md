# Sync away from home: the relay

The phone normally syncs straight with the computer on the same Wi-Fi. Away from home it
can't reach the computer, so both can meet at a **relay** you run on a server of your own:
the computer keeps a connection open there, the phone dials in, and the relay joins the
two connections.

What flows through it is the same Noise session as at home, end to end between your
devices. The relay has no key: it sees ciphertext, connection times and sizes, and the
IP addresses of your devices. It stores nothing and logs no tokens or addresses.

- The computer waits under a random token it shares with paired phones (in the QR code,
  and inside the encrypted sync). Someone who learned the token could make a sync fail,
  not read or change data.
- The phone tries home first, then the relay. The computer must be awake with Jabuti open.
- Data, settings and keys stay on your devices, as before.

## Run it

Any small Linux server works (it uses a few MB of memory). On the server:

```bash
curl https://sh.rustup.rs -sSf | sh -s -- -y --profile minimal
git clone https://github.com/lgili/jabuti && cd jabuti
~/.cargo/bin/cargo build --release -p jabuti-relay
sudo install target/release/jabuti-relay /usr/local/bin/
```

Keep it running with systemd, in `/etc/systemd/system/jabuti-relay.service`:

```ini
[Unit]
Description=Jabuti sync relay
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/jabuti-relay 0.0.0.0:47376
Restart=always
DynamicUser=yes
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload && sudo systemctl enable --now jabuti-relay
sudo ufw allow 47376/tcp   # and in your provider's cloud firewall, if it has one
```

## Use it

On the computer: Settings → Phone → **Sync away from home**, type the server's address
(`relay.example.com` or `203.0.113.7`; the port defaults to 47376) and save. Within half a
minute it says *Connected*. Then sync the phone once at home so it learns the relay (a phone
paired afterwards gets it in the QR code). From then on it syncs anywhere.
