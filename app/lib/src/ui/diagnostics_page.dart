// The diagnostic report (docs/plans/app-settings.md G10): the user reads
// it here first, then copies or saves it.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../words.dart';
import 'parts.dart';
import 'theme.dart';

class DiagnosticsPage extends StatefulWidget {
  const DiagnosticsPage({super.key, required this.c});

  final AppController c;

  @override
  State<DiagnosticsPage> createState() => _DiagnosticsPageState();
}

class _DiagnosticsPageState extends State<DiagnosticsPage> {
  String? _report;
  String? _error;

  @override
  void initState() {
    super.initState();
    _make();
  }

  Future<void> _make() async {
    try {
      final report = await widget.c.diagnostics();
      if (mounted) setState(() => _report = report);
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    }
  }

  void _say(String text) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
  }

  Future<void> _copy(String report) async {
    await Clipboard.setData(ClipboardData(text: report));
    _say('Report copied');
  }

  Future<void> _save(String report) async {
    try {
      final name = reportFileName(clock());
      if (await widget.c.host.saveText(name, report)) _say('Report saved');
    } catch (e) {
      _say(errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final report = _report;
    final text = Theme.of(context).textTheme;
    return Scaffold(
      appBar: const ColumnAppBar(title: Text('Diagnostic report')),
      body: PageList(
        children: [
          if (_error != null) Note(danger: true, child: Text(_error!)),
          if (report == null && _error == null) const LoadingBar(),
          if (report != null) ...[
            Wrap(
              spacing: Space.s,
              runSpacing: Space.s,
              children: [
                FilledButton(
                  key: const Key('report-save'),
                  onPressed: () => _save(report),
                  child: const Text('Save'),
                ),
                OutlinedButton(
                  key: const Key('report-copy'),
                  onPressed: () => _copy(report),
                  child: const Text('Copy'),
                ),
              ],
            ),
            const SizedBox(height: Space.m),
            Card(
              child: Padding(
                padding: const EdgeInsets.all(Space.l),
                child: SelectableText(
                  report,
                  key: const Key('report-text'),
                  style: text.bodySmall,
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
