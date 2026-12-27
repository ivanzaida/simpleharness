using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

// The person works on this computer meanwhile.
class Quiet : Form {
  public Quiet() {
    StartPosition = FormStartPosition.Manual;
    ShowInTaskbar = false;
  }
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override CreateParams CreateParams {
    get { var made = base.CreateParams; made.ExStyle |= 0x08000080; return made; }
  }
}

static class Forms {
  static void Say(string line) { Console.Out.WriteLine(line); Console.Out.Flush(); }

  [STAThread]
  static void Main(string[] at) {
    Application.EnableVisualStyles();
    var place = new Point(int.Parse(at[0]), -9000);
    // Windows limits the height to that of the monitor even when the form is off screen.
    var form = new Quiet { Location = place, Size = new Size(560, 500), Text = "forms" };
    int x = 0, y = 0;
    Action<string, Control> add = (name, control) => {
      control.Name = name;
      control.AccessibleName = name;
      control.Location = new Point(x, y);
      y += control.Height + 6;
      form.Controls.Add(control);
      Say("handle " + name + " " + control.Handle.ToInt64());
    };
    Say("handle form " + form.Handle.ToInt64());

    var field = new TextBox { Width = 200 };
    field.TextChanged += (_, e) => Say("field=" + field.Text);
    add("field", field);
    var text = new TextBox { Width = 200, Height = 60, Multiline = true };
    text.TextChanged += (_, e) => Say("text=" + text.Text.Replace("\r\n", "|"));
    add("text", text);
    var word = new TextBox { Width = 200, UseSystemPasswordChar = true };
    word.TextChanged += (_, e) => Say("word changed");
    add("word", word);
    var button = new Button { Text = "Go" };
    button.Click += (_, e) => Say("clicked");
    add("button", button);
    var off = new Button { Text = "Off", Enabled = false };
    add("off", off);
    var opens = new Button { Text = "Open" };
    Action dialog = () => {
      using (var asks = new Quiet { Location = place, Size = new Size(200, 100), Text = "dialog" }) {
        var closes = new Button { Text = "Close", DialogResult = DialogResult.OK };
        asks.Controls.Add(closes);
        asks.Shown += (_, e) => Say("dialog " + asks.Handle.ToInt64() + " " + closes.Handle.ToInt64());
        asks.ShowDialog(form);
      }
      Say("dialog closed");
    };
    opens.Click += (_, e) => dialog();
    add("opens", opens);
    var check = new CheckBox { Text = "check" };
    check.CheckedChanged += (_, e) => Say("check=" + check.Checked);
    add("check", check);
    var list = new ListBox { Height = 60 };
    for (int i = 0; i < 30; i++) list.Items.Add("item " + i);
    list.SelectedIndexChanged += (_, e) => Say("list=" + list.SelectedIndex);
    add("list", list);
    var combo = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
    foreach (var name in new[] { "Red", "Green", "Blue" }) combo.Items.Add(name);
    combo.SelectedIndexChanged += (_, e) => Say("combo=" + combo.Text);
    add("combo", combo);
    var panel = new Panel { Size = new Size(200, 60) };
    panel.MouseDown += (_, e) => Say("panel " + e.Button + " " + e.X + "," + e.Y);
    panel.Click += (_, e) => Say("panel clicked");
    panel.MouseWheel += (_, e) => Say("panel wheel " + e.Delta + " " + e.X + "," + e.Y);
    add("panel", panel);

    x = 220;
    y = 0;
    var slider = new TrackBar { Maximum = 10, Width = 200 };
    slider.ValueChanged += (_, e) => Say("slider=" + slider.Value);
    add("slider", slider);
    var tabs = new TabControl { Size = new Size(200, 50) };
    foreach (var name in new[] { "First", "Second" }) tabs.TabPages.Add(name);
    tabs.SelectedIndexChanged += (_, e) => Say("tabs=" + tabs.SelectedTab.Text);
    add("tabs", tabs);
    var number = new NumericUpDown();
    number.ValueChanged += (_, e) => Say("number=" + number.Value);
    add("number", number);
    var radio = new RadioButton { Text = "radio" };
    radio.CheckedChanged += (_, e) => Say("radio=" + radio.Checked);
    add("radio", radio);

    var many = new ListBox { Height = 60, SelectionMode = SelectionMode.MultiExtended };
    for (int i = 0; i < 20; i++) many.Items.Add("line " + i);
    many.Items.Add("same");
    many.Items.Add("same");
    many.SelectedIndexChanged += (_, e) => Say("many=" + string.Join(",", many.SelectedItems.Cast<string>()));
    add("many", many);
    var rows = new ListView { View = View.Details, Size = new Size(200, 60), FullRowSelect = true };
    rows.Columns.Add("Name", 100);
    for (int i = 0; i < 30; i++) rows.Items.Add("row " + i);
    rows.ItemSelectionChanged += (_, e) => { if (e.IsSelected) Say("rows=" + e.Item.Text); };
    add("rows", rows);
    var tree = new TreeView { Size = new Size(200, 60) };
    foreach (var name in new[] { "Pine", "Oak" }) tree.Nodes.Add(name).Nodes.Add("leaf of " + name);
    tree.AfterSelect += (_, e) => Say("tree=" + e.Node.Text);
    tree.AfterExpand += (_, e) => Say("tree opened " + e.Node.Text);
    add("tree", tree);
    var tools = new ToolStrip { Dock = DockStyle.None, AutoSize = false, Size = new Size(300, 30) };
    tools.Items.Add("Run", null, (_, e) => Say("ran"));
    tools.Items.Add("Ask", null, (_, e) => dialog());
    add("tools", tools);

    form.Shown += (_, e) => Say("ready");
    Application.Run(form);
  }
}
