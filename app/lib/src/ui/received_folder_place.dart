import 'package:material_ui/material_ui.dart';

import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Where a folder from another device goes on a PC, and the button to put
/// it somewhere else.
class ReceivedFolderPlace extends StatelessWidget {
  const ReceivedFolderPlace({
    super.key,
    required this.title,
    required this.parent,
    required this.chosen,
    this.onChoose,
  });

  final String title;
  final DefaultParent? parent;
  final String? chosen;
  final VoidCallback? onChoose;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final note = chosen == null ? parent?.note : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(title, style: text.titleSmall),
        const SizedBox(height: Space.s),
        Text(
          switch ((chosen, parent)) {
            (final String c, _) => 'In $c',
            (null, final DefaultParent p) =>
              'In ${p.path}, in a new folder with its name',
            (null, null) => 'Choose a folder for it first',
          },
          key: const Key('join-where'),
          style: text.bodyMedium,
        ),
        if (note != null) ...[
          const SizedBox(height: Space.m),
          Note(icon: LinePaths.info, child: Text(note)),
        ],
        const SizedBox(height: Space.m),
        OutlinedButton(
          key: const Key('join-choose-folder'),
          onPressed: onChoose,
          child: const Text('Choose another folder'),
        ),
      ],
    );
  }
}
