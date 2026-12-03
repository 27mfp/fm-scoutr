# Third-party notices

Scoutr is MIT-licensed (see `LICENSE`). It includes code from the projects below, under their own
licences.

## MadDogFG/fm27-assistant-mcp

The plugin's inbox reader (`plugin/Inbox/Inbox.cs` and the `plugin/Inbox/Inbox.*.cs` partials) is ported from
[MadDogFG/fm27-assistant-mcp](https://github.com/MadDogFG/fm27-assistant-mcp).

```text
MIT License

Copyright (c) 2026 FM27 Assistant Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

```

## FootballManagerMCP/FootballManagerMCP

The event log's UI-event and binding-write streams (`plugin/Discovery/EventLog.Streams.cs`) follow
the approach of the `InteropRecorder` in
[FootballManagerMCP/FootballManagerMCP](https://github.com/FootballManagerMCP/FootballManagerMCP):
which game methods to hook, the per-frame de-duplication between their layers, and the chatter
it filters. The experiment save runner and the bridge's explicit load record follow the same
project's `SaveSession` and `LastSavedPreferences`.

```text
MIT License

Copyright (c) 2026 Leo Paradowski

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## xattr

`vendor/xattr` is a patched copy of the [`xattr`](https://crates.io/crates/xattr) crate (ADR 0005),
dual-licensed MIT or Apache-2.0; its licence files are in that folder.

## Lucide icons

The icons in `crates/fm-app/assets/icons` are from [Lucide](https://lucide.dev) under the ISC
licence, in `crates/fm-app/assets/icons/LICENSE`.
