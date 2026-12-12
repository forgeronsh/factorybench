# Plugins

The core knows files: an item is a file, the report is a file, the events are a file. An outside
system (a tracker, a CRM) meets the core through a plugin, so loopless needs no knowledge of it.

A plugin is a folder `<home>/plugins/<name>/` with a manifest and any executable, in any language:

```toml
# plugin.toml
name = "linear"          # the folder name
protocol = 0             # the only version; a different number is refused
exec = ["sh", "linear.sh"]   # run from the plugin folder, with the arguments below added

[source]                 # present: the plugin can give items

[hooks]
on = ["work.done", "work.failed"]   # event kinds wanted; empty means all
```

It is called as a process, once per request, never as a daemon. `LOOPLESS_HOME` and
`LOOPLESS_PLUGIN_DIR` are set. A call that takes more than 60 seconds is killed (600 for `loopless plugin`).

| call | stdin | stdout | exit |
| --- | --- | --- | --- |
| `exec source get ID` | none | the item (`loopless.item/0`), checked against its schema | 0, else the reason on stderr |
| `exec hook` | one event (`loopless.hook/0`) with two more fields, `report_file` and `item_file` | ignored | 0 delivered, else retried by the next delivery |
| `exec ANYTHING ...` | none | printed as is | `loopless plugin NAME -- ANYTHING ...` passes the arguments through |

What uses it:

- `loopless run --source NAME ID` and `loopless start ID --source NAME`: the item comes from
  the plugin, and is kept as `source-item.json` in the run folder. `file` is the default;
  `source = "NAME"` in `config.toml` changes it.
- After every run started by `loopless start`, each plugin of `plugins = [...]` in `config.toml`
  (or `--plugin NAME` on `run`) gets the events it asked for. Each delivery is written to
  `<run>/plugin-NAME.jsonl`: an event already delivered is never sent twice, and a failure is
  recorded and never changes the session. Idempotence in the service is still the plugin's job,
  by the `event_id` field.

Why this small: the session report and the events are already the contract (`spec/`). A plugin
reads them, it does not extend them. There is nothing to link against, so no version of loopless
can break a plugin except by changing the spec, and no plugin can slow or break a run.

A plugin that fronts a document store (a drive, a tracker's attachments) gives the files with its
item: it downloads them first and lists them in the item's `resources` with absolute paths (and a
`sha256` if it knows one). The core never fetches a document, so the agent's run stays offline.

What a plugin must not do: block (the run is already over when hooks run), write to the run
folder, or assume order across items. Not done: a manifest registry, plugin installation
(copy the folder), signing, per-plugin settings (use environment variables), sources that list
items (`source list`).

`examples/plugins/mocktracker/` is a tracker made of files, in 30 lines of shell, to try it all.
