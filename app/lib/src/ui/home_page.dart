import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'pair_join_page.dart';
import 'pair_show_page.dart';

/// The folders and how each one stands, with the main actions.
class HomePage extends StatelessWidget {
  const HomePage({super.key, required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: c,
      builder: (context, _) => Scaffold(
        appBar: AppBar(
          title: Text('Syncmax: ${c.device?.name ?? ''}'),
          actions: [
            if (c.host.isPhone)
              IconButton(
                key: const Key('sync-now'),
                tooltip: 'Sync in the background now',
                icon: const Icon(Icons.sync),
                onPressed: c.host.syncNowInBackground,
              ),
          ],
        ),
        body: ListView(
          padding: const EdgeInsets.all(12),
          children: [
            if (c.error != null)
              Card(
                color: Theme.of(context).colorScheme.errorContainer,
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Text(c.error!),
                ),
              ),
            if (c.folders.isEmpty)
              const Padding(
                padding: EdgeInsets.all(24),
                child: Text(
                  'No folders yet. Add a folder to sync, or join a folder '
                  'that another device shares.',
                ),
              ),
            for (final f in c.folders) _FolderCard(f: f),
          ],
        ),
        bottomNavigationBar: _Actions(c: c),
      ),
    );
  }
}

class _FolderCard extends StatelessWidget {
  const _FolderCard({required this.f});

  final FolderInfo f;

  @override
  Widget build(BuildContext context) {
    final state = folderState(f);
    return Card(
      child: ListTile(
        leading: Icon(
          state == 'Up to date' ? Icons.check_circle : Icons.folder,
          semanticLabel: state,
        ),
        title: Text(f.name),
        subtitle: Text(
          [
            state,
            if (f.peers.isNotEmpty)
              'With: ${f.peers.map((p) => p.name).join(', ')}',
            f.location,
            if (f.lastError != null) 'Last error: ${f.lastError}',
            for (final h in f.held) 'Held back: $h',
          ].join('\n'),
        ),
        isThreeLine: true,
      ),
    );
  }
}

class _Actions extends StatelessWidget {
  const _Actions({required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) {
    final phone = c.host.isPhone;
    return SafeArea(
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: Wrap(
          spacing: 8,
          runSpacing: 8,
          alignment: WrapAlignment.center,
          children: [
            FilledButton.icon(
              key: const Key('add-folder'),
              icon: const Icon(Icons.create_new_folder),
              label: const Text('Add folder'),
              onPressed: () async {
                try {
                  final name = await c.addFolder();
                  if (name != null && context.mounted) {
                    _say(context, 'Syncing $name');
                  }
                } catch (e) {
                  if (context.mounted) _say(context, '$e');
                }
              },
            ),
            if (!phone)
              OutlinedButton.icon(
                key: const Key('pair-phone'),
                icon: const Icon(Icons.qr_code),
                label: const Text('Pair a phone'),
                onPressed: c.folders.isEmpty
                    ? null
                    : () => Navigator.push(
                          context,
                          MaterialPageRoute(
                            builder: (_) => PairShowPage(c: c),
                          ),
                        ),
              ),
            OutlinedButton.icon(
              key: const Key('join'),
              icon: const Icon(Icons.qr_code_scanner),
              label: Text(phone ? 'Join a PC folder' : 'Use a code'),
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute(builder: (_) => PairJoinPage(c: c)),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

void _say(BuildContext context, String text) =>
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
