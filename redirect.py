from mitmproxy import http, connection

GAME_DOMAINS = (
    "freefiremobile.com",
    "ggblueshark.com",
    "garena.com",
    "akamaihd.net",
    "ggpolarbear.com",
)

def server_connect(data: connection.ServerConnectionHookData) -> None:
    host, port = data.server.address
    print(f"[OUT] {host}:{port}")
    if any(d in host for d in GAME_DOMAINS):
        data.server.address = ("127.0.0.1", 8080)
        data.server.tls = False

def request(flow: http.HTTPFlow) -> None:
    host = flow.request.pretty_host
    print(f"[REQ] {flow.request.method} https://{host}{flow.request.path}")
    if any(d in host for d in GAME_DOMAINS):
        flow.request.scheme = "http"
        flow.request.host = "127.0.0.1"
        flow.request.port = 8080
