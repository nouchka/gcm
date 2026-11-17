"""Tiny telnet-like login server used by the end-to-end test of terminal_tab.

Usage: fake_telnet_server.py PORT EXPECTED_PASSWORD
Sends "login: ", expects a user name, then "Password: ", and answers with a
success marker only when the password matches.
"""
import socket
import sys


def read_line(conn):
    """Reads one line, skipping telnet negotiation (IAC followed by two bytes)."""
    data = b""
    while not data.endswith(b"\n"):
        chunk = conn.recv(1)
        if not chunk:
            break
        if chunk == b"\xff":
            conn.recv(2)
            continue
        data += chunk
    return data.strip().decode("utf-8", "replace")


def main():
    port, expected = int(sys.argv[1]), sys.argv[2]
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(1)
    # Tell the test that we are ready; it must not connect to probe us,
    # because the single accept below would then be used up.
    print("READY", flush=True)
    conn, _ = server.accept()
    conn.sendall(b"Welcome\r\nlogin: ")
    read_line(conn)
    # IAC WILL ECHO: the server echoes, so the client must not show the password.
    conn.sendall(b"\xff\xfb\x01Password: ")
    password = read_line(conn)
    if password == expected:
        conn.sendall(b"\r\nWELCOME-OK\r\n$ ")
    else:
        conn.sendall(b"\r\nLogin incorrect\r\n")
    # Keep the session open long enough for the test to read the screen.
    try:
        conn.recv(1)
    except OSError:
        pass


if __name__ == "__main__":
    main()
