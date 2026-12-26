using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;

class Slow : Control {
  protected override AutomationPeer OnCreateAutomationPeer() { return new Lines(this); }

  class Lines : FrameworkElementAutomationPeer, IScrollProvider {
    int at;
    public Lines(Slow of) : base(of) { }
    public override object GetPattern(PatternInterface what) {
      return what == PatternInterface.Scroll ? this : base.GetPattern(what);
    }
    public void Scroll(ScrollAmount right, ScrollAmount down) {
      System.Threading.Thread.Sleep(25);
      Wpf.Say("slow=" + ++at);
    }
    public void SetScrollPercent(double right, double down) { }
    public bool HorizontallyScrollable { get { return false; } }
    public bool VerticallyScrollable { get { return true; } }
    public double HorizontalScrollPercent { get { return -1; } }
    public double HorizontalViewSize { get { return 100; } }
    public double VerticalScrollPercent { get { return at / 100.0; } }
    public double VerticalViewSize { get { return 1; } }
  }
}

static class Wpf {
  [DllImport("user32")] static extern int GetWindowLong(IntPtr window, int what);
  [DllImport("user32")] static extern int SetWindowLong(IntPtr window, int what, int value);

  public static void Say(string line) { Console.Out.WriteLine(line); Console.Out.Flush(); }

  // All that UI Automation asks waits for its turn behind this.
  static IntPtr Hear(IntPtr window, int message, IntPtr takes, IntPtr about, ref bool handled) {
    if (message != 0x8000) return IntPtr.Zero;
    var all = Dispatcher.CurrentDispatcher;
    var busy = new System.Threading.Thread(() => {
      while (true) all.Invoke(DispatcherPriority.Send, new Action(() => System.Threading.Thread.Sleep((int)takes)));
    });
    busy.IsBackground = true;
    busy.Start();
    handled = true;
    return IntPtr.Zero;
  }

  [STAThread]
  static void Main(string[] at) {
    // The person works on this computer meanwhile.
    var window = new Window {
      Left = int.Parse(at[0]), Top = -7500, Width = 300, Height = 400, WindowStyle = WindowStyle.None,
      ShowInTaskbar = false, ShowActivated = false, Title = "wpf",
    };
    var all = new StackPanel();
    window.Content = all;
    Action<string, Control> add = (name, control) => {
      control.Height = control is ListBox ? 120 : 30;
      AutomationProperties.SetAutomationId(control, name);
      all.Children.Add(control);
    };

    var button = new Button { Content = "Go" };
    button.Click += (_, e) => Say("clicked");
    add("button", button);
    var field = new TextBox();
    field.TextChanged += (_, e) => Say("field=" + field.Text);
    add("field", field);
    var word = new PasswordBox();
    add("word", word);
    var slider = new Slider { Maximum = 10 };
    slider.ValueChanged += (_, e) => Say("slider=" + slider.Value);
    add("slider", slider);
    var combo = new ComboBox();
    foreach (var name in new[] { "Red", "Green", "Blue" }) combo.Items.Add(name);
    combo.SelectionChanged += (_, e) => Say("combo=" + combo.SelectedItem);
    add("combo", combo);
    add("slow", new Slow());
    var list = new ListBox();
    for (int i = 0; i < 500; i++) list.Items.Add("row " + i);
    list.SelectionChanged += (_, e) => Say("list=" + list.SelectedItem);
    add("list", list);
    var deep = new Button { Content = "Deep" };
    deep.Click += (_, e) => Say("deep");
    AutomationProperties.SetAutomationId(deep, "deep");
    Control around = deep;
    for (int level = 0; level < 5; level++) around = new GroupBox { Content = around };
    add("around", around);

    window.SourceInitialized += (_, e) => {
      var handle = new WindowInteropHelper(window).Handle;
      SetWindowLong(handle, -20, GetWindowLong(handle, -20) | 0x08000080);
      HwndSource.FromHwnd(handle).AddHook(Hear);
      Say("handle window " + handle.ToInt64());
    };
    window.ContentRendered += (_, e) => Say("ready");
    new Application().Run(window);
  }
}
