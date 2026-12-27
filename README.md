# M800 Control

Programa para Windows, feito em Rust, que configura o mouse **Delux M800 Ultra**. Projeto independente, sem ligação com a Delux.

![Tela de botões](imagens/botoes.png)

## O que faz

- **Botões:** troca a função de cada botão, com teclas, mídia, macros e programas.
- **Sensor:** níveis de DPI, taxa de resposta, altura, Motion Sync e outros ajustes.
- **Macros e perfis:** grava macros e troca de perfil conforme o programa aberto.
- **Bateria:** nível, histórico e calibragem do gasto em uso e ocioso.

![Tela do sensor](imagens/sensor.png)
![Tela de macros](imagens/macros.png)

## Como usar

Baixe o [M800-Control.zip](M800-Control.zip), extraia e abra o `M800 Control.exe`. As configurações ficam na pasta `dados`, ao lado do programa.

O programa não tem assinatura digital, então o Windows pode mostrar um aviso na primeira vez.

## Funciona em outros mouses da Delux?

Foi feito e testado só no **M800 Ultra**. A Delux usa programas diferentes para cada modelo, e pelo menos o M600 Pro se identifica de outro jeito no USB, então o M800 Control não o reconhece. Para outro modelo, seria preciso adaptar e testar com o mouse em mãos.

## Limites conhecidos

- Testado em um único mouse, no Windows 11 de 64 bits.
- Pelo cabo, o mouse testado trabalha a no máximo 1000 Hz.
- No modo cabo, a porcentagem da bateria pode ficar parada. Para acompanhar a carga, ligue o receptor e use o modo 2.4G.

## Como compilar

Precisa do [Rust](https://rustup.rs) e das ferramentas de C++ do Visual Studio.

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

O programa sai na pasta `M800 Control`. Se usar o `cargo` direto e o vinculador der o erro 1104, o caminho da pasta está longo demais: use `--target-dir` com um caminho curto.

Testes sem o mouse:

```powershell
cargo test
```

O `test.ps1` testa o programa inteiro e precisa do mouse conectado: ele grava no mouse e devolve a configuração no fim. O começo do arquivo explica como rodar.

## Créditos

O mapa do protocolo vem do projeto [M800-Ultra-WebDriver](https://github.com/TC-zerol/M800-Ultra-WebDriver), de TC-zerol, sob licença MIT. Veja [LICENCAS.txt](LICENCAS.txt). As licenças das bibliotecas usadas estão em [LICENCAS-BIBLIOTECAS.txt](LICENCAS-BIBLIOTECAS.txt).
