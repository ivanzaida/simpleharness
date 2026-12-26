using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Web.Script.Serialization;
using System.Windows.Forms;

[assembly: AssemblyTitle("Berth Form")]
[assembly: AssemblyProduct("Berth Form")]

class BerthForm : Form {
  const int NoActivate = 0x08000000, ToolWindow = 0x80, AppWindow = 0x40000;
  static readonly bool unseen = Environment.GetEnvironmentVariable("SIMPLEHARNESS_UNSEEN") == "1";
  static readonly string folder = AppDomain.CurrentDomain.BaseDirectory;

  readonly TableLayoutPanel rows = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, Padding = new Padding(16), AutoScroll = true };
  readonly Dictionary<string, TextBox> texts = new Dictionary<string, TextBox>();
  readonly List<CheckBox> boxes = new List<CheckBox>();
  readonly DateTimePicker from = new DateTimePicker { AccessibleName = "From", Format = DateTimePickerFormat.Custom, CustomFormat = "yyyy-MM-dd", Width = 200 };
  readonly ComboBox kind = new ComboBox { AccessibleName = "Kind", DropDownStyle = ComboBoxStyle.DropDownList, Width = 200 };
  readonly Label said = new Label { AutoSize = true };

  protected override bool ShowWithoutActivation { get { return unseen; } }

  protected override CreateParams CreateParams {
    get {
      var made = base.CreateParams;
      if (unseen) made.ExStyle = made.ExStyle & ~AppWindow | NoActivate | ToolWindow;
      return made;
    }
  }

  BerthForm() {
    Text = "Berth Form";
    ClientSize = new Size(520, 480);
    MinimumSize = Size;
    ShowInTaskbar = !unseen;
    StartPosition = unseen ? FormStartPosition.Manual : FormStartPosition.CenterScreen;
    if (unseen) Location = new Point(SystemInformation.VirtualScreen.Right + 200, SystemInformation.VirtualScreen.Top);
    rows.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
    rows.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
    foreach (var name in new[] { "Name", "Boat", "Town", "Telephone", "Berth" }) {
      texts[name] = new TextBox { AccessibleName = name, Width = 280 };
      Row(name, texts[name]);
    }
    Row("From", from);
    kind.Items.AddRange(new object[] { "Single", "Couple", "Family", "Youth", "Guest", "Company" });
    kind.SelectedIndex = 0;
    Row("Kind", kind);
    foreach (var name in new[] { "Key to the boathouse", "Berth in winter", "Newsletter by post" }) {
      var box = new CheckBox { Text = name, AutoSize = true, Checked = name.StartsWith("Newsletter") };
      boxes.Add(box);
      Row("", box);
    }
    var send = new Button { Text = "Send", AutoSize = true };
    send.Click += delegate { Send(); };
    Row("", send);
    Row("", said);
    Controls.Add(rows);
    var values = Path.Combine(folder, "values.json");
    if (File.Exists(values)) {
      foreach (var value in new JavaScriptSerializer().Deserialize<Dictionary<string, string>>(File.ReadAllText(values))) {
        texts[value.Key].Text = value.Value;
      }
    }
  }

  void Row(string name, Control control) {
    rows.Controls.Add(new Label { Text = name == "" ? "" : name + ":", AutoSize = true, Anchor = AnchorStyles.Left });
    rows.Controls.Add(control);
  }

  void Send() {
    var form = new Dictionary<string, object>();
    foreach (var text in texts) form[text.Key] = text.Value.Text;
    form["From"] = from.Value.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
    form["Kind"] = kind.Text;
    foreach (var box in boxes) form[box.Text] = box.Checked;
    File.AppendAllText(Path.Combine(folder, "sent.jsonl"), new JavaScriptSerializer().Serialize(form) + "\n");
    said.Text = "Sent.";
  }

  [STAThread]
  static void Main() {
    Application.EnableVisualStyles();
    Application.Run(new BerthForm());
  }
}
