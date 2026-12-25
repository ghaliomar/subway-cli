# Environment variables

Every environment variable `subway` reads, including those its HTTP client reads for
proxies and certificates. `subway` has no variables of its own for settings: those go
in the [config file](../config.md).

## Colors and width

| Variable | Effect |
|---|---|
| `NO_COLOR` | Set to anything but an empty string, no colors on any stream. |
| `COLORTERM` | `truecolor` or `24bit`, in any case, gives the lines' exact colors; otherwise the nearest of the standard 256. |
| `COLUMNS` | The width to lay output out for when it doesn't go to a terminal: a whole number above 0; one over 1000 counts as 1000. |

See [Colors, width and text](terminal.md) for the whole rule.

## The config file

| Variable | Systems | Effect |
|---|---|---|
| `XDG_CONFIG_HOME` | macOS, Linux and other Unix | The config file is `$XDG_CONFIG_HOME/subway/config.toml`. Unset or empty, `~/.config` is used. A relative path counts from the current directory. |
| `HOME` | macOS, Linux and other Unix | Your home folder, for `~/.config`. Unset or empty, the home folder in your user account's record is used. |
| `APPDATA` | Windows | The config file is `%APPDATA%\subway\config.toml`. Unset or empty, there's no place for it. |

On macOS, too, the file is under `~/.config`, not `~/Library/Application Support`.
When there's no place for it, `subway fav` fails with `can't find a config directory:
set XDG_CONFIG_HOME or HOME` (on Windows, `set APPDATA`), and the other commands go on
without favorites or settings. `subway fav list` shows the path in use. See
[The config file](../config.md).

## Proxies

`subway` reaches the MTA through a proxy if one of these names it. They're read by
`ureq`, the HTTP client `subway` is built with:

| Variable | Effect |
|---|---|
| `ALL_PROXY`, `all_proxy` | The proxy for every request. |
| `HTTPS_PROXY`, `https_proxy` | The proxy, if none of the above is set. |
| `HTTP_PROXY`, `http_proxy` | The proxy, if none of the above is set. It's used for the MTA's addresses too, though they're HTTPS. |
| `NO_PROXY`, `no_proxy` | Hosts to reach directly, separated by commas: `api-endpoint.mta.info`, `*.mta.info` or `.mta.info` for every host under `mta.info`, or `*` for all. |

They're tried in that order, capitals first, and the first that's set to a proxy's
address is used; one set to something that isn't an address, such as an empty
string, is passed over.

The proxy's address is `http://host:port` or `https://host:port`, with
`user:password@` before the host if it needs them. Without `http://` or `https://`,
`http://` is assumed. `subway` asks the proxy to connect it to the MTA (HTTP
`CONNECT`), so the connection to the MTA stays encrypted end to end.

SOCKS proxies (`socks5://` and the like) aren't supported, and are ignored without a
word: `subway` connects directly. And since `ALL_PROXY` is read first, an `ALL_PROXY`
naming a SOCKS proxy means `HTTPS_PROXY` isn't used either.

A proxy that can't be reached makes every feed fail with `no connection`.

## Certificates

On Linux and other Unix systems but macOS, `subway` checks the MTA's certificate
against the system's CA certificates, which it finds where the system's CA
certificates package keeps them. These move them:

| Variable | Effect |
|---|---|
| `SSL_CERT_FILE` | A file of CA certificates, in PEM format, to use instead of the system's. |
| `SSL_CERT_DIR` | Directories of CA certificate files, separated by `:`, to use instead of the system's. |

If either is set, only the certificates they name are used. On macOS and Windows,
`subway` uses the system's own trust store, and these variables aren't read. See
[Files and network](files-and-network.md#https-and-certificates).

## For the tests only

A build of `subway` made for its tests, with the `test-hooks` feature, reads two more:

| Variable | Effect |
|---|---|
| `SUBWAY_FIXTURES` | A directory of saved feeds to read instead of the network: `<feed>.pb` for each trip feed and `alerts.json` for the alerts. Several directories, separated as in `PATH`, give one per refresh in `--watch`. |
| `SUBWAY_NOW` | The time to take as now, in Unix seconds. Several, separated by commas, give one per refresh. |

Releases are never built with that feature, so these do nothing in the `subway` you
install. Every example in this book was made with them, from the saved feeds in the
repository's `tests/fixtures`. [CONTRIBUTING.md](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md)
explains them.

## Not read

- `CLICOLOR`, `CLICOLOR_FORCE` and `TERM`: colors depend only on whether the output is
  a terminal, `NO_COLOR` and `COLORTERM`.
- `TZ`: times are always New York time.
- `LANG` and the other locale variables: `subway` writes English, with the MTA's names
  as they are.
