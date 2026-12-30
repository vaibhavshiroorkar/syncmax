// Naming and moving items on the Files page (D52): the dialog that asks
// for a name, and the page that asks where to move to.

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'files_parts.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Ask for a name and hand it to [save]. What [save] throws shows under
/// the field, and the dialog stays, so the user can change the name.
/// Answers whether it was saved.
Future<bool> askName(
  BuildContext context, {
  required String title,
  required String button,
  required Future<void> Function(String name) save,
  String name = '',
  bool isDir = true,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (_) => _NameDialog(
        title: title,
        button: button,
        save: save,
        name: name,
        isDir: isDir,
      ),
    ) ??
    false;

/// Ask for a new folder's name and make it in [dir]; its path, or null if
/// the user changed their mind.
Future<String?> askNewFolder(
  BuildContext context,
  AppController c,
  FolderInfo folder,
  String dir,
) async {
  String? made;
  await askName(
    context,
    title: 'New folder',
    button: 'Create',
    save: (name) async =>
        made = await c.app.makeDir(folderId: folder.id, dir: dir, name: name),
  );
  return made;
}

class _NameDialog extends StatefulWidget {
  const _NameDialog({
    required this.title,
    required this.button,
    required this.save,
    required this.name,
    required this.isDir,
  });

  final String title;
  final String button;
  final Future<void> Function(String name) save;
  final String name;
  final bool isDir;

  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final _name = TextEditingController.fromValue(
    TextEditingValue(
      text: widget.name,
      selection: TextSelection(baseOffset: 0, extentOffset: _stem),
    ),
  );
  final _focus = FocusNode();
  String? _error;
  bool _saving = false;

  /// The name without its extension: that part is rarely meant to change.
  int get _stem {
    final dot = widget.isDir ? 0 : widget.name.lastIndexOf('.');
    return dot > 0 ? dot : widget.name.length;
  }

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving || _name.text.trim().isEmpty) return;
    setState(() => _saving = true);
    try {
      await widget.save(_name.text);
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _error = errorText(e);
      });
      _focus.requestFocus();
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.title),
    content: TextField(
      key: const Key('name-field'),
      controller: _name,
      focusNode: _focus,
      autofocus: true,
      decoration: InputDecoration(
        labelText: 'Name',
        errorText: _error,
        errorMaxLines: 5,
      ),
      onChanged: (_) => setState(() => _error = null),
      // Keeps the keyboard up for a name that is refused.
      onEditingComplete: _save,
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context, false),
        child: const Text('Cancel'),
      ),
      FilledButton(
        key: const Key('name-save'),
        onPressed: _saving || _name.text.trim().isEmpty ? null : _save,
        child: Text(widget.button),
      ),
    ],
  );
}

/// Where to move [files]: the subfolders of the synced folder, one level at
/// a time. Pops with the directory chosen ('' for the top), or null.
class MovePage extends StatefulWidget {
  const MovePage({
    super.key,
    required this.c,
    required this.folder,
    required this.files,
    required this.start,
  });

  final AppController c;
  final FolderInfo folder;
  final List<FileInfo> files;

  /// The directory it opens in.
  final String start;

  @override
  State<MovePage> createState() => _MovePageState();
}

class _MovePageState extends State<MovePage> {
  late String dir = widget.start;

  /// The subfolders of [dir]; null until they are read.
  List<FileInfo>? _dirs;
  String? _error;

  late final _moving = {for (final f in widget.files) f.path};

  /// Everything is in [dir] already.
  bool get _same => widget.files.every((f) => dirName(f.path) == dir);

  @override
  void initState() {
    super.initState();
    _go(dir);
  }

  /// Show [to]. A list gives folders first, so it is read up to its first
  /// file.
  Future<void> _go(String to) async {
    setState(() {
      dir = to;
      _dirs = null;
      _error = null;
    });
    try {
      final found = <FileInfo>[];
      String? next;
      do {
        final page = await widget.c.app.listFiles(
          folderId: widget.folder.id,
          dir: to,
          sort: FileSort.name,
          search: '',
          cursor: next,
          limit: 1000,
        );
        found.addAll(page.items);
        next = page.next;
      } while (next != null && found.last.isDir);
      if (!mounted || dir != to) return;
      setState(() => _dirs = [...found.where((f) => f.isDir)]);
    } catch (e) {
      if (mounted && dir == to) setState(() => _error = errorText(e));
    }
  }

  void _up(int levels) {
    var to = dir;
    for (var i = 0; i < levels; i++) {
      to = dirName(to);
    }
    _go(to);
  }

  Future<void> _new() async {
    final made = await askNewFolder(context, widget.c, widget.folder, dir);
    if (made != null && mounted) await _go(made);
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: dir.isEmpty,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) _up(1);
    },
    child: Scaffold(
      appBar: ColumnAppBar(
        leading: IconButton(
          key: const Key('move-cancel'),
          tooltip: 'Cancel',
          icon: const LineIcon(LinePaths.close),
          // Not a "back", which goes up a level.
          onPressed: () => Navigator.of(context).pop(),
        ),
        title: PageTitle('Move to...', subtitle: itemsText(widget.files)),
        actions: [
          TextButton.icon(
            key: const Key('move-new-folder'),
            icon: const LineIcon(LinePaths.folderPlus, size: 20),
            label: const Text('New folder'),
            onPressed: _new,
          ),
          const SizedBox(width: Space.s),
        ],
      ),
      body: LayoutBuilder(
        builder: (context, box) {
          final page = Space.page(box.maxWidth);
          return ListView(
            padding: page,
            children: [
              if (dir.isEmpty)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: Space.m),
                  child: Text(
                    widget.folder.name,
                    style: Theme.of(context).textTheme.labelLarge,
                  ),
                )
              else
                Crumbs(top: widget.folder.name, dir: dir, onUp: _up),
              const SizedBox(height: Space.s),
              ..._list(),
            ],
          );
        },
      ),
      bottomNavigationBar: _bar(),
    ),
  );

  List<Widget> _list() {
    final dirs = _dirs;
    if (_error != null) return [Note(danger: true, child: Text(_error!))];
    if (dirs == null) return const [LoadingBar()];
    if (dirs.isEmpty) return const [EmptyHint('No folders in here.')];
    return [
      for (final f in dirs) ...[
        ListTile(
          key: Key('move-to-${f.path}'),
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.s),
          leading: const LineIcon(LinePaths.folder, size: 24),
          title: Text(f.name, overflow: TextOverflow.ellipsis),
          subtitle: _moving.contains(f.path) ? const Text('Being moved') : null,
          trailing: const LineIcon(LinePaths.chevronRight, size: 20),
          enabled: !_moving.contains(f.path),
          onTap: () => _go(f.path),
        ),
        const Divider(),
      ],
    ];
  }

  Widget _bar() {
    final name = dir.isEmpty ? widget.folder.name : baseName(dir);
    return ActionBar(
      children: [
        FilledButton(
          key: const Key('move-here'),
          onPressed: _same ? null : () => Navigator.of(context).pop(dir),
          child: Text(
            _same ? 'Already in $name' : 'Move to $name',
            overflow: TextOverflow.ellipsis,
          ),
        ),
      ],
    );
  }
}
