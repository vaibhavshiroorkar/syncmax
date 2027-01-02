// What Syncmax knows about a file, from a button in the viewer.

import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'theme.dart';
import 'thumbs.dart';

Future<void> showDetails(
  BuildContext context,
  AppController c,
  FolderInfo folder,
  FileInfo file,
) => showModalBottomSheet<void>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  builder: (_) => DetailsSheet(c: c, folder: folder, file: file),
);

/// A photo's width and height as it is shown, or null if Flutter cannot
/// read its kind (HEIC on Windows, camera raw files) or it is over [limit].
Future<(int, int)?> photoSize(
  SyncmaxApp app,
  String folderId,
  String path, {
  int limit = 100 * 1024 * 1024,
}) async {
  final file = await app.readFile(folderId: folderId, path: path, limit: limit);
  if (file.cut) return null;
  final buffer = await ui.ImmutableBuffer.fromUint8List(file.bytes);
  try {
    // Reads the header only, not the picture.
    final d = await ui.ImageDescriptor.encoded(buffer);
    final size = (d.width, d.height);
    d.dispose();
    return size;
  } catch (e) {
    debugPrint('no size in pixels for $path: $e');
    return null;
  } finally {
    buffer.dispose();
  }
}

class DetailsSheet extends StatefulWidget {
  const DetailsSheet({
    super.key,
    required this.c,
    required this.folder,
    required this.file,
  });

  final AppController c;
  final FolderInfo folder;
  final FileInfo file;

  @override
  State<DetailsSheet> createState() => _DetailsSheetState();
}

class _DetailsSheetState extends State<DetailsSheet> {
  /// The photo's size in pixels. Its line is there from the start, so
  /// nothing moves when the answer comes.
  String pixels = '...';

  bool get _photo => kindOf(widget.file.path) == FileKind.photo;

  @override
  void initState() {
    super.initState();
    if (_photo) _measure();
  }

  Future<void> _measure() async {
    String text;
    try {
      final size = await photoSize(
        widget.c.app,
        widget.folder.id,
        widget.file.path,
      );
      text = size == null ? 'Unknown' : pixelsText(size.$1, size.$2);
    } catch (e) {
      text = errorText(e);
    }
    if (mounted) setState(() => pixels = text);
  }

  @override
  Widget build(BuildContext context) {
    final f = widget.file;
    final waiting = incomingText(f);
    final rows = [
      ('Name', f.name),
      (
        'Folder',
        [
          widget.folder.name,
          ...dirName(f.path).split('/'),
        ].where((d) => d.isNotEmpty).join(' / '),
      ),
      ('Type', typeText(f.path)),
      ('Size', exactSizeText(f.size)),
      if (_photo) ('Pixels', pixels),
      ('Changed', dateText(f.modifiedMs)),
      if (f.madeHere || f.madeOn != null)
        ('Changed on', f.madeHere ? 'This device' : f.madeOn!),
      if (waiting != null) ('Waiting', waiting),
    ];
    return SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(Space.xl, 0, Space.xl, Space.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: const EdgeInsets.only(bottom: Space.s),
              child: Text(
                'Details',
                style: Theme.of(context).textTheme.titleMedium,
              ),
            ),
            for (final (label, value) in rows) _row(context, label, value),
          ],
        ),
      ),
    );
  }

  Widget _row(BuildContext context, String label, String value) {
    final style = Theme.of(context).textTheme.bodyMedium!;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.s),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 104,
            child: Text(
              label,
              style: style.copyWith(color: MaxColors.of(context).inkSoft),
            ),
          ),
          Expanded(
            child: Text(
              value,
              key: Key('detail-${label.toLowerCase()}'),
              style: style,
            ),
          ),
        ],
      ),
    );
  }
}
