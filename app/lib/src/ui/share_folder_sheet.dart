// Which folder to share, once a code from another device asks for one.

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../words.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Ask which folder to share; its name, or null if the user changed their
/// mind. Asks also when there is only one: a scanned code must not share
/// anything by itself.
Future<String?> askShareFolder(BuildContext context, AppController c) =>
    showModalBottomSheet<String>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (_) => ShareFolderSheet(c: c),
    );

class ShareFolderSheet extends StatefulWidget {
  const ShareFolderSheet({super.key, required this.c});

  final AppController c;

  @override
  State<ShareFolderSheet> createState() => _ShareFolderSheetState();
}

class _ShareFolderSheetState extends State<ShareFolderSheet> {
  String? _error;

  Future<void> _another() async {
    try {
      final name = await widget.c.addFolder();
      if (name != null && mounted) Navigator.pop(context, name);
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    const side = EdgeInsets.symmetric(horizontal: Space.xl);
    return SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.only(bottom: Space.l),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: side,
              child: Text(
                'Which folder do you want to share?',
                style: text.titleMedium,
              ),
            ),
            const SizedBox(height: Space.xs),
            Padding(
              padding: side,
              child: Text(
                'The device that shows the code gets everything in it, and '
                'the two stay in sync.',
                style: text.bodyMedium!.copyWith(
                  color: MaxColors.of(context).inkSoft,
                ),
              ),
            ),
            const SizedBox(height: Space.s),
            for (final f in widget.c.folders)
              ListTile(
                key: Key('share-${f.name}'),
                contentPadding: side,
                leading: const LineIcon(LinePaths.folder, size: 24),
                title: Text(f.name),
                subtitle: Text(locationText(f.location)),
                onTap: () => Navigator.pop(context, f.name),
              ),
            ListTile(
              key: const Key('share-another'),
              contentPadding: side,
              leading: const LineIcon(LinePaths.folderPlus, size: 24),
              title: const Text('Choose another folder'),
              subtitle: const Text('Any folder on this device'),
              onTap: _another,
            ),
            if (_error != null)
              Padding(
                padding: side,
                child: Note(
                  danger: true,
                  child: Text(_error!, key: const Key('share-error')),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
