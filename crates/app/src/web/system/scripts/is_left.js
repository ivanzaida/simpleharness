new Promise(left => {
  const looks = () => {
    if (document.hasFocus()) return;
    removeEventListener('blur', looks);
    left(true);
  };
  addEventListener('blur', looks);
})
