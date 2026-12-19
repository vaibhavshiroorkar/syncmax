// Adding a folder on a PC (D26): name it, and it goes in
// Documents/Syncmax/<name>, made if missing. "Choose another folder" opens
// the picker as before. A phone has no sheet: its picker opens at
// Documents/Syncmax.

import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../host.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Open the add-folder sheet. Returns the new folder's name, or null if
/// the user closed the sheet or cancelled the picker.
Future<String?> showAddFolder(BuildContext context, AppController c) =>
    showModalBottomSheet<String>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (_) => AddFolderSheet(c: c),
    );

class AddFolderSheet extends StatefulWidget {
  const AddFolderSheet({super.key, required this.c});

  final AppController c;

  @override
  State<AddFolderSheet> createState() => _AddFolderSheetState();
}

class _AddFolderSheetState extends State<AddFolderSheet> {
  final _name = TextEditingController();
  DefaultParent? _parent;
  String? _error;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final p = await widget.c.host.defaultParent();
      if (mounted) setState(() => _parent = p);
    } catch (e) {
      // No Documents and no home: only the picker is left.
      if (mounted) setState(() => _error = errorText(e));
    }
  }

  String get _typed => _name.text.trim();

  Future<void> _create() async {
    final parent = _parent;
    if (parent == null || _typed.isEmpty || _busy) return;
    await _run(() => widget.c.addFolderIn(parent.path, _typed));
  }

  Future<void> _choose() => _run(widget.c.addFolder);

  /// Add a folder one way; close the sheet with its name, or show why not.
  Future<void> _run(Future<String?> Function() add) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final name = await add();
      if (name != null && mounted) Navigator.pop(context, name);
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final parent = _parent;
    final where = parent == null
        ? null
        : localPath(Platform.operatingSystem, parent.path, _typed);
    return SafeArea(
      child: SingleChildScrollView(
        padding: EdgeInsets.fromLTRB(
          Space.xl,
          0,
          Space.xl,
          Space.xl + MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text('Add a folder', style: text.titleMedium),
            const SizedBox(height: Space.l),
            if (parent != null) ...[
              TextField(
                key: const Key('new-folder-name'),
                controller: _name,
                autofocus: true,
                decoration: const InputDecoration(labelText: 'Folder name'),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) => _create(),
              ),
              const SizedBox(height: Space.s),
              Text(
                _typed.isEmpty
                    ? 'It goes in $where'
                    : 'It goes in $where, made if missing',
                key: const Key('new-folder-path'),
                style: text.bodySmall,
              ),
              if (parent.note != null) ...[
                const SizedBox(height: Space.m),
                Note(
                  icon: LinePaths.info,
                  child: Text(parent.note!, key: const Key('parent-note')),
                ),
              ],
              const SizedBox(height: Space.l),
            ],
            Wrap(
              spacing: Space.s,
              runSpacing: Space.s,
              children: [
                if (parent != null)
                  FilledButton.icon(
                    key: const Key('create-folder'),
                    icon: const LineIcon(LinePaths.folderPlus),
                    label: const Text('Add folder'),
                    onPressed: _busy || _typed.isEmpty ? null : _create,
                  ),
                OutlinedButton(
                  key: const Key('choose-folder'),
                  onPressed: _busy ? null : _choose,
                  child: const Text('Choose another folder'),
                ),
              ],
            ),
            if (_error != null) ...[
              const SizedBox(height: Space.l),
              Note(
                danger: true,
                child: Text(_error!, key: const Key('add-folder-error')),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
